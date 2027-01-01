//! Where a card is in a frame: four corners, and the projection that maps the
//! card's own coordinates onto them.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub(crate) fn distance(self, other: Point) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// A card's outline in frame pixels: its top left, top right, bottom right and
/// bottom left corner, the card's own top, whichever way up it is in the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad(pub [Point; 4]);

impl Quad {
    /// A whole image that is a card and nothing else, as a scan is.
    pub fn whole(width: usize, height: usize) -> Self {
        let (w, h) = (width as f32, height as f32);
        Quad([
            Point::new(0.0, 0.0),
            Point::new(w, 0.0),
            Point::new(w, h),
            Point::new(0.0, h),
        ])
    }

    /// The same outline with the card turned a quarter `turns` times, so the
    /// corner that was its top left is now `turns` corners on.
    pub fn turned(self, turns: usize) -> Self {
        let c = self.0;
        Quad(std::array::from_fn(|i| c[(i + turns) % 4]))
    }

    /// Side `side` (from corner `side` to the next) moved outwards along its
    /// normal by `share` of the card's size across it; inwards when negative.
    pub(crate) fn nudged(self, side: usize, share: f32) -> Self {
        let mut c = self.0;
        let (a, b) = (c[side], c[(side + 1) % 4]);
        let across = (c[(side + 1) % 4].distance(c[(side + 2) % 4])
            + c[(side + 3) % 4].distance(c[side]))
            / 2.0;
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len = dx.hypot(dy).max(1e-6);
        let mut normal = Point::new(dy / len, -dx / len);
        let centre = Point::new(
            c.iter().map(|p| p.x).sum::<f32>() / 4.0,
            c.iter().map(|p| p.y).sum::<f32>() / 4.0,
        );
        let mid = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        if (mid.x - centre.x) * normal.x + (mid.y - centre.y) * normal.y < 0.0 {
            normal = Point::new(-normal.x, -normal.y);
        }
        let d = share * across;
        for i in [side, (side + 1) % 4] {
            c[i] = Point::new(c[i].x + normal.x * d, c[i].y + normal.y * d);
        }
        Quad(c)
    }

    pub(crate) fn sides(&self) -> [f32; 4] {
        let c = self.0;
        std::array::from_fn(|i| c[i].distance(c[(i + 1) % 4]))
    }

    /// Shoelace, so the same whichever way round the corners go.
    pub(crate) fn area(&self) -> f32 {
        let c = self.0;
        let twice: f32 = (0..4)
            .map(|i| c[i].x * c[(i + 1) % 4].y - c[(i + 1) % 4].x * c[i].y)
            .sum();
        twice.abs() / 2.0
    }

    /// Card coordinates, (0, 0) its top left and (1, 1) its bottom right, to
    /// frame pixels.
    pub(crate) fn projection(&self) -> Projection {
        let [p0, p1, p2, p3] = self.0;
        let (dx1, dx2, dx3) = (p1.x - p2.x, p3.x - p2.x, p0.x - p1.x + p2.x - p3.x);
        let (dy1, dy2, dy3) = (p1.y - p2.y, p3.y - p2.y, p0.y - p1.y + p2.y - p3.y);
        let det = dx1 * dy2 - dx2 * dy1;
        let (g, h) = if det.abs() < 1e-9 {
            (0.0, 0.0)
        } else {
            ((dx3 * dy2 - dx2 * dy3) / det, (dx1 * dy3 - dx3 * dy1) / det)
        };
        Projection([
            p1.x - p0.x + g * p1.x,
            p3.x - p0.x + h * p3.x,
            p0.x,
            p1.y - p0.y + g * p1.y,
            p3.y - p0.y + h * p3.y,
            p0.y,
            g,
            h,
        ])
    }
}

pub(crate) struct Projection([f32; 8]);

impl Projection {
    pub(crate) fn map(&self, u: f32, v: f32) -> Point {
        let [a, b, c, d, e, f, g, h] = self.0;
        let w = g * u + h * v + 1.0;
        Point::new((a * u + b * v + c) / w, (d * u + e * v + f) / w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_projection_puts_the_corners_on_the_corners() {
        let q = Quad([
            Point::new(10.0, 20.0),
            Point::new(110.0, 30.0),
            Point::new(120.0, 180.0),
            Point::new(5.0, 160.0),
        ]);
        let p = q.projection();
        for (corner, (u, v)) in
            q.0.iter()
                .zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])
        {
            let got = p.map(u, v);
            assert!(got.distance(*corner) < 1e-3, "{got:?} vs {corner:?}");
        }
    }
}
