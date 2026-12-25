//! Image coordinates are oriented pixel centres. The original application's order is TL, BL, BR, TR.
use anyhow::{Result, ensure};
use image::RgbaImage;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn inside(self, (w, h): (u32, u32)) -> bool {
        w > 0
            && h > 0
            && (0.0..=(w - 1) as f64).contains(&self.x)
            && (0.0..=(h - 1) as f64).contains(&self.y)
    }
    fn distance(self, other: Point) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
    pub fn rescale(self, from: (u32, u32), to: (u32, u32)) -> Self {
        let scale = |v: f64, a: u32, b: u32| (v / (a - 1) as f64) * (b - 1) as f64;
        Self {
            x: scale(self.x, from.0, to.0),
            y: scale(self.y, from.1, to.1),
        }
    }
}

// Inverse homography from the unit square to a convex quadrilateral.
pub struct Warp {
    x: [f64; 3],
    y: [f64; 3],
    g: f64,
    h: f64,
    pub size: (u32, u32),
}

impl Warp {
    pub fn new(points: &[Point], source: (u32, u32)) -> Result<Self> {
        let &[a, d, c, b] = points else {
            anyhow::bail!("请先标完四个角")
        };
        for i in 0..4 {
            let (p, q, r) = (points[i], points[(i + 1) % 4], points[(i + 2) % 4]);
            ensure!(p.inside(source), "标记超出原图范围");
            ensure!(
                p.distance(q) >= 1.0
                    && (q.x - p.x) * (r.y - q.y) - (q.y - p.y) * (r.x - q.x) < -1e-6,
                "请从左上角逆时针标记，四边不能交叉或重合"
            );
        }
        let w = a.distance(b).max(d.distance(c)).round() as u32 + 1;
        let h = a.distance(d).max(b.distance(c)).round() as u32 + 1;
        let (dx, dy) = (b.x - c.x, b.y - c.y);
        let (ex, ey) = (d.x - c.x, d.y - c.y);
        let (sx, sy) = (a.x - b.x + c.x - d.x, a.y - b.y + c.y - d.y);
        let det = dx * ey - dy * ex;
        let g = (sx * ey - sy * ex) / det;
        let h_projective = (dx * sy - dy * sx) / det;
        let coeff = |a: f64, b: f64, d: f64| [b * (1.0 + g) - a, d * (1.0 + h_projective) - a, a];
        Ok(Self {
            x: coeff(a.x, b.x, d.x),
            y: coeff(a.y, b.y, d.y),
            g,
            h: h_projective,
            size: (w, h),
        })
    }

    fn at(&self, u: f64, v: f64) -> (f64, f64) {
        let z = 1.0 + self.g * u + self.h * v;
        let value = |[a, b, c]: [f64; 3]| (a * u + b * v + c) / z;
        (value(self.x), value(self.y))
    }

    pub fn render(&self, src: &RgbaImage, limit: Option<u32>) -> Result<RgbaImage> {
        let (mut w, mut h) = self.size;
        if let Some(max) = limit.filter(|n| *n < w.max(h)) {
            let ratio = max as f64 / w.max(h) as f64;
            w = ((w as f64 * ratio).round() as u32).max(2);
            h = ((h as f64 * ratio).round() as u32).max(2);
        }
        ensure!(
            u64::from(w) * u64::from(h) <= 120_000_000,
            "矫正后的尺寸过大，请缩小选区"
        );
        let mut dst = RgbaImage::new(w, h);
        dst.par_chunks_mut(w as usize * 4)
            .enumerate()
            .for_each(|(iy, row)| {
                let v = iy as f64 / (h - 1) as f64;
                for (ix, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let (x, y) = self.at(ix as f64 / (w - 1) as f64, v);
                    sample(src, x, y, pixel);
                }
            });
        Ok(dst)
    }
}

// Weight colours by coverage so transparent edges do not get a dark fringe.
fn sample(src: &RgbaImage, x: f64, y: f64, out: &mut [u8]) {
    let x = x.clamp(0.0, (src.width() - 1) as f64);
    let y = y.clamp(0.0, (src.height() - 1) as f64);
    let (i, j) = (x as u32, y as u32);
    let (k, l) = ((i + 1).min(src.width() - 1), (j + 1).min(src.height() - 1));
    let (u, v) = ((x - i as f64) as f32, (y - j as f64) as f32);
    let mut rgba = [0.0; 4];
    for (px, py, weight) in [
        (i, j, (1. - u) * (1. - v)),
        (k, j, u * (1. - v)),
        (i, l, (1. - u) * v),
        (k, l, u * v),
    ] {
        let p = src.get_pixel(px, py);
        let alpha = p[3] as f32 * weight;
        for channel in 0..3 {
            rgba[channel] += p[channel] as f32 * alpha;
        }
        rgba[3] += alpha;
    }
    if rgba[3] > 0.0 {
        for c in 0..3 {
            out[c] = (rgba[c] / rgba[3]).round() as u8;
        }
        out[3] = rgba[3].round() as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(x: f64, y: f64) -> Point {
        Point { x, y }
    }
    #[test]
    fn all_four_corners_and_projective_centre() {
        let q = [p(2., 0.), p(0., 8.), p(10., 8.), p(8., 0.)];
        let warp = Warp::new(&q, (11, 9)).unwrap();
        assert_eq!(warp.size, (11, 9));
        for ((u, v), pt) in [(0., 0.), (0., 1.), (1., 1.), (1., 0.)].into_iter().zip(q) {
            let (x, y) = warp.at(u, v);
            assert!(pt.distance(p(x, y)) < 1e-8);
        }
        let (x, y) = warp.at(0.5, 0.5);
        assert!(p(x, y).distance(p(5., 3.)) < 1e-8);
    }
    #[test]
    fn identity_keeps_every_edge() {
        let src = RgbaImage::from_fn(9, 7, |x, y| image::Rgba([x as u8, y as u8, 1, 255]));
        let q = [p(0., 0.), p(0., 6.), p(8., 6.), p(8., 0.)];
        assert_eq!(
            Warp::new(&q, src.dimensions())
                .unwrap()
                .render(&src, None)
                .unwrap(),
            src
        );
    }
    #[test]
    fn rejects_crossed_collinear_reversed_or_outside_points() {
        let (a, b, c, d) = (p(0., 0.), p(0., 6.), p(8., 6.), p(8., 0.));
        for quad in [
            [a, c, b, d],
            [a, b, b, d],
            [a, d, c, b],
            [a, b, c, p(9., 0.)],
            [a, b, c, p(4., 3.)],
        ] {
            assert!(Warp::new(&quad, (9, 7)).is_err());
        }
    }
}
