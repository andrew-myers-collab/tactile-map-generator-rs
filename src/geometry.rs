//! 2D geometry: segment distance, axis boxes, plan-to-map transform, fit scale.

/// A point (x, y).
pub type Pt = (f64, f64);
/// An axis box (x0, y0, x1, y1).
pub type Rect = (f64, f64, f64, f64);

/// At or below this distance (mm) two segments touch.
pub const TOUCH: f64 = 0.01;

fn clamp01(v: f64) -> f64 {
    v.max(0.0).min(1.0)
}

/// Closest points of segments p1-q1 and p2-q2: (distance, point on 1, point on 2).
pub fn segment_distance(p1: Pt, q1: Pt, p2: Pt, q2: Pt) -> (f64, Pt, Pt) {
    let d1 = (q1.0 - p1.0, q1.1 - p1.1);
    let d2 = (q2.0 - p2.0, q2.1 - p2.1);
    let r = (p1.0 - p2.0, p1.1 - p2.1);
    let a = d1.0 * d1.0 + d1.1 * d1.1;
    let e = d2.0 * d2.0 + d2.1 * d2.1;
    let f = d2.0 * r.0 + d2.1 * r.1;
    let eps = 1e-12;
    let (s, t) = if a <= eps && e <= eps {
        (0.0, 0.0)
    } else if a <= eps {
        (0.0, clamp01(f / e))
    } else {
        let c = d1.0 * r.0 + d1.1 * r.1;
        if e <= eps {
            (clamp01(-c / a), 0.0)
        } else {
            let b = d1.0 * d2.0 + d1.1 * d2.1;
            let denom = a * e - b * b;
            let s = if denom > eps { clamp01((b * f - c * e) / denom) } else { 0.0 };
            let t = (b * s + f) / e;
            if t < 0.0 {
                (clamp01(-c / a), 0.0)
            } else if t > 1.0 {
                (clamp01((b - c) / a), 1.0)
            } else {
                (s, t)
            }
        }
    };
    let c1 = (p1.0 + d1.0 * s, p1.1 + d1.1 * s);
    let c2 = (p2.0 + d2.0 * t, p2.1 + d2.1 * t);
    ((c1.0 - c2.0).hypot(c1.1 - c2.1), c1, c2)
}

/// Distance from a box to segment p-q; 0 when an end point is inside the box.
pub fn box_segment_distance(b: Rect, p: Pt, q: Pt) -> f64 {
    let (x0, y0, x1, y1) = b;
    for pt in [p, q].iter() {
        if x0 <= pt.0 && pt.0 <= x1 && y0 <= pt.1 && pt.1 <= y1 {
            return 0.0;
        }
    }
    let corners: [Pt; 4] = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    let mut best = f64::INFINITY;
    for i in 0..4 {
        let d = segment_distance(corners[i], corners[(i + 1) % 4], p, q).0;
        if d < best {
            best = d;
        }
    }
    best
}

/// Gap between two boxes; 0 when they overlap or touch.
pub fn box_distance(a: Rect, b: Rect) -> f64 {
    let dx = 0.0f64.max(b.0 - a.2).max(a.0 - b.2);
    let dy = 0.0f64.max(b.1 - a.3).max(a.1 - b.3);
    dx.hypot(dy)
}

/// True when the boxes share area (touching edges do not count).
pub fn boxes_overlap(a: Rect, b: Rect) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

/// True when the box is inside the outer box.
pub fn box_inside(b: Rect, outer: Rect) -> bool {
    b.0 >= outer.0 && b.1 >= outer.1 && b.2 <= outer.2 && b.3 <= outer.3
}

/// Plan point in meters to map point in mm (Y up).
pub fn to_map(pt: Pt, origin: Pt, scale: f64, margin: f64) -> Pt {
    (margin + (pt.0 - origin.0) * scale, margin + (pt.1 - origin.1) * scale)
}

/// Largest scale (mm per m) that fits the plate, rounded down to 0.5.
pub fn fit_scale(plate_w: f64, plate_h: f64, margin: f64, dx: f64, dy: f64, title_h: f64) -> f64 {
    let sx = if dx > 0.0 { (plate_w - 2.0 * margin) / dx } else { f64::INFINITY };
    let sy = if dy > 0.0 { (plate_h - 2.0 * margin - title_h) / dy } else { f64::INFINITY };
    let s = sx.min(sy);
    if s.is_infinite() {
        return 10.0;
    }
    (s * 2.0 + 1e-9).floor() / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_segments() {
        let (d, c1, c2) = segment_distance((0.0, 0.0), (10.0, 0.0), (0.0, 2.0), (10.0, 2.0));
        assert!((d - 2.0).abs() < 1e-12);
        assert!((c1.1 - 0.0).abs() < 1e-12 && (c2.1 - 2.0).abs() < 1e-12);
    }

    #[test]
    fn crossing_segments_touch() {
        let d = segment_distance((0.0, 0.0), (10.0, 10.0), (0.0, 10.0), (10.0, 0.0)).0;
        assert!(d <= TOUCH);
    }

    #[test]
    fn boxes() {
        assert_eq!(box_distance((0.0, 0.0, 1.0, 1.0), (4.0, 5.0, 6.0, 6.0)), 5.0);
        assert!(!boxes_overlap((0.0, 0.0, 1.0, 1.0), (1.0, 0.0, 2.0, 1.0)));
        assert_eq!(box_segment_distance((0.0, 0.0, 2.0, 2.0), (1.0, 1.0), (9.0, 9.0)), 0.0);
        assert!((box_segment_distance((0.0, 0.0, 2.0, 2.0), (5.0, 0.0), (5.0, 2.0)) - 3.0).abs() < 1e-12);
    }

    #[test]
    fn fit_scale_rounds_down_to_half() {
        // (280 - 20) / 30 = 8.67 -> 8.5
        assert_eq!(fit_scale(280.0, 215.0, 10.0, 30.0, 12.0, 11.65), 8.5);
        assert_eq!(fit_scale(280.0, 215.0, 10.0, 0.0, 0.0, 11.65), 10.0);
    }
}
