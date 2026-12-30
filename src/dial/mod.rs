mod font;
pub(crate) mod street;
type Rgb = [f32; 3];
pub(crate) const CELL_W: u32 = 12;
pub(super) const TAU: f32 = std::f32::consts::TAU;
pub(super) fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 1 inside, 0 outside, a pixel wide edge at `edge` from the shape's middle.
pub(super) fn inside(dist: f32, edge: f32) -> f32 {
    1.0 - smooth(edge - 0.75, edge + 0.75, dist)
}

#[inline(always)]
fn to_u8(v: f32) -> u8 {
    (v + 0.5) as u8
}

/// Straight-RGBA8 CPU canvas.
pub(super) struct Canvas<'a> {
    rgba: &'a mut [u8],
    pub(super) width: i32,
    pub(super) height: i32,
    /// Rows that may be painted, the first and one past the last.
    rows: (i32, i32),
    scale: f32,
}

impl<'a> Canvas<'a> {
    fn new(rgba: &'a mut [u8], width: i32, height: i32) -> Self {
        Self {
            rgba,
            width,
            height,
            rows: (0, height),
            scale: 1.,
        }
    }
}

impl Canvas<'_> {
    /// `colour` at coverage `alpha` over the pixel at `(x, y)` (straight alpha).
    pub(super) fn over(&mut self, x: i32, y: i32, colour: Rgb, alpha: f32) {
        let shown = (0..self.width).contains(&x)
            && (0..self.height).contains(&y)
            && (self.rows.0..self.rows.1).contains(&y);
        if alpha <= 0.0 || !shown {
            return;
        }
        let at = (y * self.width + x) as usize * 4;
        let px = &mut self.rgba[at..at + 4];
        let a = alpha.min(1.0);
        // Opaque paint, or paint over nothing: the colour as it is.
        if a >= 1.0 || px[3] == 0 {
            for n in 0..3 {
                px[n] = to_u8(colour[n] * 255.0);
            }
            px[3] = to_u8(a * 255.0);
            return;
        }
        let keep = f32::from(px[3]) / 255.0 * (1.0 - a);
        let per = 1.0 / (a + keep);
        let (paint, under) = (a * 255.0 * per, keep * per);
        for n in 0..3 {
            px[n] = to_u8(colour[n] * paint + f32::from(px[n]) * under);
        }
        px[3] = to_u8((a + keep) * 255.0);
    }

    /// Calls `each(canvas, x, y, dx, dy, r)` for pixels whose centre is `inner..=outer` from
    /// `centre`. With `arc`, only pixels in the box round that sector (angles `a0 <= a1`) are tried.
    pub(super) fn ring(
        &mut self,
        (cx, cy): (f32, f32),
        inner: f32,
        outer: f32,
        arc: Option<(f32, f32)>,
        mut each: impl FnMut(&mut Self, i32, i32, f32, f32, f32),
    ) {
        let k = self.scale;
        let (cx, cy, inner, outer) = (cx * k, cy * k, inner * k, outer * k);
        if outer <= 0.0 {
            return;
        }
        let inner = inner.max(0.0);
        let (lo, hi) = match arc {
            Some((a0, a1)) if a1 - a0 < TAU => sector_box(inner, outer, a0, a1),
            _ => ((-outer, -outer), (outer, outer)),
        };
        let x0 = ((cx + lo.0 - 1.0).floor() as i32).max(0);
        let y0 = ((cy + lo.1 - 1.0).floor() as i32).max(0);
        let x1 = ((cx + hi.0 + 1.0).ceil() as i32).min(self.width - 1);
        let y1 = ((cy + hi.1 + 1.0).ceil() as i32).min(self.height - 1);
        let (in2, out2) = (inner * inner, outer * outer);
        for y in y0..=y1 {
            let dy = y as f32 + 0.5 - cy;
            let dy2 = dy * dy;
            if dy2 > out2 {
                continue;
            }
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - cx;
                let r2 = dx * dx + dy2;
                if r2 <= out2 && r2 >= in2 {
                    each(self, x, y, dx / k, dy / k, r2.sqrt() / k);
                }
            }
        }
    }

    /// Rounded rectangle filled with `colour` at `alpha` (and optional outline thickness).
    pub(super) fn rrect(
        &mut self,
        (x0, y0): (f32, f32),
        (x1, y1): (f32, f32),
        radius: f32,
        colour: Rgb,
        alpha: f32,
        stroke: Option<f32>,
    ) {
        let k = self.scale;
        let (x0, y0, x1, y1, radius, stroke) = (
            x0 * k,
            y0 * k,
            x1 * k,
            y1 * k,
            radius * k,
            stroke.map(|s| s * k),
        );
        let cx = (x0 + x1) * 0.5;
        let cy = (y0 + y1) * 0.5;
        let hx = ((x1 - x0) * 0.5 - radius).max(0.0);
        let hy = ((y1 - y0) * 0.5 - radius).max(0.0);
        let pad = stroke.unwrap_or(0.0) + 2.0;
        for y in (y0 - pad).floor() as i32..=(y1 + pad).ceil() as i32 {
            for x in (x0 - pad).floor() as i32..=(x1 + pad).ceil() as i32 {
                let dx = (x as f32 + 0.5 - cx).abs() - hx;
                let dy = (y as f32 + 0.5 - cy).abs() - hy;
                let dist = (dx.max(0.0).hypot(dy.max(0.0))) + dx.max(dy).min(0.0) - radius;
                let cov = match stroke {
                    Some(t) => inside(dist.abs(), t * 0.5),
                    None => inside(dist, 0.0),
                };
                if cov > 0.0 {
                    self.over(x, y, colour, cov * alpha);
                }
            }
        }
    }

    /// The polygon of `points` (even-odd), four samples a pixel each way.
    pub(super) fn polygon(&mut self, points: &[(f32, f32)], colour: Rgb) {
        self.polygon_alpha(points, colour, 1.0);
    }

    pub(super) fn polygon_alpha(&mut self, points: &[(f32, f32)], colour: Rgb, alpha: f32) {
        let scaled;
        let points = if self.scale == 1. {
            points
        } else {
            scaled = points
                .iter()
                .map(|(x, y)| (x * self.scale, y * self.scale))
                .collect::<Vec<_>>();
            &scaled
        };
        let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for &(x, y) in points {
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
        // Where each edge crosses a sample row; a sample is inside when an odd number lie right of it.
        let mut cross: Vec<f32> = Vec::with_capacity(points.len());
        for y in lo.1.floor() as i32..hi.1.ceil() as i32 {
            let (x0, x1) = (lo.0.floor() as i32, hi.0.ceil() as i32);
            let mut hits = vec![0u32; (x1 - x0).max(0) as usize];
            for sy in 0..4 {
                let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                cross.clear();
                for (i, &(ax, ay)) in points.iter().enumerate() {
                    let (bx, by) = points[(i + 1) % points.len()];
                    if (ay > py) != (by > py) {
                        cross.push(ax + (py - ay) / (by - ay) * (bx - ax));
                    }
                }
                if cross.is_empty() {
                    continue;
                }
                for (n, x) in (x0..x1).enumerate() {
                    for sx in 0..4 {
                        let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                        let right = cross.iter().filter(|&&cx| px < cx).count();
                        hits[n] += (right % 2) as u32;
                    }
                }
            }
            for (n, x) in (x0..x1).enumerate() {
                if hits[n] > 0 {
                    self.over(x, y, colour, (hits[n] as f32 / 16.0) * alpha);
                }
            }
        }
    }

    /// Calls `each` for pixels within `radius + 1.5` of `centre`.
    pub(super) fn disc(
        &mut self,
        (cx, cy): (f32, f32),
        radius: f32,
        each: impl FnMut(&mut Self, i32, i32, f32, f32, f32),
    ) {
        self.ring((cx, cy), 0., radius + 1.5, None, each);
    }
    pub(super) fn text(
        &mut self,
        runs: &[(&str, Rgb)],
        centre: f32,
        top: f32,
        size: f32,
        slant: f32,
    ) {
        let (centre, top, size) = (centre * self.scale, top * self.scale, size * self.scale);
        let cell = CELL_W as f32 * size;
        let count: usize = runs.iter().map(|(text, _)| text.chars().count()).sum();
        let mut left = centre - cell * count as f32 / 2.0;
        for (text, colour) in runs {
            for c in text.chars() {
                if c.is_ascii_digit() {
                    self.digit(c, left + size, top, size, slant, *colour);
                } else if c != ' ' {
                    self.glyph(font::glyph(c), left + size, top, size, slant, *colour);
                }
                left += cell;
            }
        }
    }

    fn glyph(
        &mut self,
        glyph: [[bool; 10]; 18],
        left: f32,
        top: f32,
        size: f32,
        slant: f32,
        colour: Rgb,
    ) {
        let (wide, tall) = (glyph[0].len() as f32, glyph.len() as f32);
        let lean = |v: f32| slant * (14.0 - v);
        let spread = (slant * 14.0 * size).ceil() as i32 + 1;
        for y in top.floor() as i32..(top + tall * size).ceil() as i32 {
            let (v0, v1) = ((y as f32 - top) / size, (y as f32 + 1.0 - top) / size);
            let shift = lean((v0 + v1) / 2.0);
            for x in left.floor() as i32 - spread..(left + wide * size).ceil() as i32 + spread {
                let (u0, u1) = (
                    (x as f32 - left) / size - shift,
                    (x as f32 + 1.0 - left) / size - shift,
                );
                let mut cover = 0.0f32;
                for (gy, row) in glyph
                    .iter()
                    .enumerate()
                    .take(v1.ceil().max(0.0) as usize)
                    .skip(v0.max(0.0) as usize)
                {
                    let high = v1.min(gy as f32 + 1.0) - v0.max(gy as f32);
                    for (gx, &set) in row
                        .iter()
                        .enumerate()
                        .take(u1.ceil().max(0.0) as usize)
                        .skip(u0.max(0.0) as usize)
                    {
                        if set {
                            cover += high * (u1.min(gx as f32 + 1.0) - u0.max(gx as f32));
                        }
                    }
                }
                self.over(x, y, colour, cover / ((u1 - u0) * (v1 - v0)));
            }
        }
    }
}

/// The box `(min, max)`, from the centre, round the ring sector `inner..outer`, angles `a0..=a1`.
fn sector_box(inner: f32, outer: f32, a0: f32, a1: f32) -> ((f32, f32), (f32, f32)) {
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    let mut take = |r: f32, a: f32| {
        let (x, y) = (r * a.cos(), r * a.sin());
        lo = (lo.0.min(x), lo.1.min(y));
        hi = (hi.0.max(x), hi.1.max(y));
    };
    for a in [a0, a1] {
        take(inner, a);
        take(outer, a);
    }
    let quarter = std::f32::consts::FRAC_PI_2;
    let mut n = (a0 / quarter).ceil();
    while n * quarter <= a1 {
        take(outer, n * quarter);
        n += 1.0;
    }
    (lo, hi)
}

impl Canvas<'_> {
    fn digit(&mut self, c: char, left: f32, top: f32, size: f32, slant: f32, col: Rgb) {
        // Rounded centre lines in the same 10 by 14 cell as the original numerals.
        let path: &[(i32, i32)] = match c {
            '0' => &[
                (3, 1),
                (7, 1),
                (9, 3),
                (9, 11),
                (7, 13),
                (3, 13),
                (1, 11),
                (1, 3),
                (3, 1),
            ],
            '1' => &[(2, 4), (6, 1), (6, 13)],
            '2' => &[
                (1, 3),
                (3, 1),
                (7, 1),
                (9, 3),
                (9, 5),
                (1, 12),
                (1, 13),
                (9, 13),
            ],
            '3' => &[
                (1, 1),
                (9, 1),
                (4, 6),
                (7, 6),
                (9, 8),
                (9, 11),
                (7, 13),
                (3, 13),
                (1, 11),
            ],
            '4' => &[(7, 13), (7, 1), (1, 9), (9, 9)],
            '5' => &[
                (9, 1),
                (1, 1),
                (1, 6),
                (7, 6),
                (9, 8),
                (9, 11),
                (7, 13),
                (3, 13),
                (1, 11),
            ],
            '6' => &[
                (8, 1),
                (4, 1),
                (1, 5),
                (1, 11),
                (3, 13),
                (7, 13),
                (9, 11),
                (9, 8),
                (7, 6),
                (3, 6),
                (1, 8),
            ],
            '7' => &[(1, 1), (9, 1), (3, 13)],
            '8' => &[
                (3, 7),
                (1, 5),
                (1, 3),
                (3, 1),
                (7, 1),
                (9, 3),
                (9, 5),
                (7, 7),
                (3, 7),
                (1, 9),
                (1, 11),
                (3, 13),
                (7, 13),
                (9, 11),
                (9, 9),
                (7, 7),
            ],
            _ => &[
                (2, 13),
                (6, 13),
                (9, 9),
                (9, 3),
                (7, 1),
                (3, 1),
                (1, 3),
                (1, 6),
                (3, 8),
                (7, 8),
                (9, 6),
            ],
        };
        let r = (size * 1.06).max(0.55);
        let mut segs = [(0., 0., 0., 0., 0.); 16];
        for (slot, p) in segs.iter_mut().zip(path.windows(2)) {
            let point = |(x, y): (i32, i32)| {
                (
                    left + (x as f32 + (14 - y) as f32 * slant) * size,
                    top + y as f32 * size,
                )
            };
            let (x, y) = point(p[0]);
            let (a, b) = point(p[1]);
            let (u, v) = (a - x, b - y);
            *slot = (x, y, u, v, 1. / (u * u + v * v));
        }
        for j in top.floor() as i32 - 1..(top + 14. * size).ceil() as i32 + 1 {
            for i in left.floor() as i32 - 1..(left + (10. + 14. * slant) * size).ceil() as i32 + 1
            {
                let mut dist = f32::MAX;
                for &(x, y, u, v, inv) in &segs[..path.len() - 1] {
                    let (a, b) = (i as f32 + 0.5 - x, j as f32 + 0.5 - y);
                    let t = ((a * u + b * v) * inv).clamp(0., 1.);
                    dist = dist.min((a - u * t).powi(2) + (b - v * t).powi(2));
                }
                self.over(i, j, col, (r + 0.5 - dist.sqrt()).clamp(0., 1.));
            }
        }
    }
}
