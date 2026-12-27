//! Points and curves. Only `+ - * /` and `sqrt` are used on floats, which IEEE 754
//! rounds the same way everywhere, so every machine gets the same pixels.

pub const PI: f64 = std::f64::consts::PI;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

pub const fn pt(x: f64, y: f64) -> Pt {
    Pt { x, y }
}

impl std::ops::Add for Pt {
    type Output = Pt;
    fn add(self, o: Pt) -> Pt {
        pt(self.x + o.x, self.y + o.y)
    }
}

impl std::ops::Sub for Pt {
    type Output = Pt;
    fn sub(self, o: Pt) -> Pt {
        pt(self.x - o.x, self.y - o.y)
    }
}

impl std::ops::Mul<f64> for Pt {
    type Output = Pt;
    fn mul(self, k: f64) -> Pt {
        pt(self.x * k, self.y * k)
    }
}

impl Pt {
    pub fn len(self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    pub fn unit(self) -> Pt {
        let l = self.len();
        if l > 0.0 {
            self * (1.0 / l)
        } else {
            Pt::default()
        }
    }

    pub fn dot(self, o: Pt) -> f64 {
        self.x * o.x + self.y * o.y
    }

    pub fn cross(self, o: Pt) -> f64 {
        self.x * o.y - self.y * o.x
    }

    pub fn perp(self) -> Pt {
        pt(-self.y, self.x)
    }
}

/// Sine and cosine of an angle in degrees, without the platform's maths library.
pub fn sin_cos(deg: f64) -> (f64, f64) {
    let turns = deg / 90.0;
    let quarter = turns.round();
    let r = (turns - quarter) * (PI / 2.0);
    let r2 = r * r;
    let (mut s, mut c, mut ts, mut tc) = (r, 1.0, r, 1.0);
    for i in 1..9 {
        let n = f64::from(2 * i);
        tc *= -r2 / ((n - 1.0) * n);
        ts *= -r2 / (n * (n + 1.0));
        c += tc;
        s += ts;
    }
    match (quarter as i64).rem_euclid(4) {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// The point at `radius` and `deg` degrees from `centre`.
pub fn polar(centre: Pt, radius: f64, deg: f64) -> Pt {
    let (s, c) = sin_cos(deg);
    pt(centre.x + radius * c, centre.y + radius * s)
}

/// Appends a cubic Bezier from the last point of `path` as straight pieces.
pub fn cubic(path: &mut Vec<Pt>, c1: Pt, c2: Pt, end: Pt) {
    let Some(&start) = path.last() else { return };
    let span = (c1 - start).len() + (c2 - c1).len() + (end - c2).len();
    let n = ((span / 4.0) as usize).clamp(4, 48);
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let u = 1.0 - t;
        path.push(
            start * (u * u * u)
                + c1 * (3.0 * u * u * t)
                + c2 * (3.0 * u * t * t)
                + end * (t * t * t),
        );
    }
}

/// Appends a gentle arc to `end`, bulging by `bulge` of the chord to the side `towards`.
pub fn lobe(path: &mut Vec<Pt>, end: Pt, bulge: f64, towards: Pt) {
    let Some(&start) = path.last() else { return };
    let chord = end - start;
    let mut n = chord.unit().perp();
    if n.dot(towards - start) < 0.0 {
        n = n * -1.0;
    }
    let lift = n * (chord.len() * bulge * 4.0 / 3.0);
    cubic(
        path,
        start + chord * (1.0 / 3.0) + lift,
        start + chord * (2.0 / 3.0) + lift,
        end,
    );
}

/// Where the lines `p + t*d` and `q + u*e` meet, as `(t, u)`.
pub fn meet(p: Pt, d: Pt, q: Pt, e: Pt) -> Option<(f64, f64)> {
    let den = d.cross(e);
    if den.abs() < 1e-9 {
        return None;
    }
    let w = q - p;
    Some((w.cross(e) / den, w.cross(d) / den))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_and_cosine_are_accurate() {
        for i in -720..720 {
            let deg = f64::from(i) * 0.7;
            let (s, c) = sin_cos(deg);
            let r = deg.to_radians();
            assert!((s - r.sin()).abs() < 1e-12, "sin {deg}");
            assert!((c - r.cos()).abs() < 1e-12, "cos {deg}");
        }
    }
}
