//! Narrow-phase collision tests (spec §9.2: AABB and Circle). Shapes are described relative to
//! their centre, so every pair test is "two centres + two shapes". Normals point from `a` to `b`.
//!
//! Not done yet: SAT for rotated / convex shapes (spec §9.3 step 6).

use glam::Vec2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// Axis-aligned box, `half` = half extents.
    Box { half: Vec2 },
    Circle { radius: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    /// Unit vector pointing from `a` towards `b`: moving `b` along it (or `a` against it) separates them.
    pub normal: Vec2,
    /// Overlap depth along `normal`; always > 0.
    pub penetration: f32,
}

pub fn bounds(shape: &Shape, center: Vec2) -> (Vec2, Vec2) {
    match *shape {
        Shape::Box { half } => (center - half, center + half),
        Shape::Circle { radius } => (center - Vec2::splat(radius), center + Vec2::splat(radius)),
    }
}

pub fn contains_point(shape: &Shape, center: Vec2, p: Vec2) -> bool {
    match *shape {
        Shape::Box { half } => {
            let d = (p - center).abs();
            d.x <= half.x && d.y <= half.y
        }
        Shape::Circle { radius } => p.distance_squared(center) <= radius * radius,
    }
}

fn sign_or_one(v: f32) -> f32 {
    if v < 0.0 { -1.0 } else { 1.0 }
}

fn box_box(ca: Vec2, ha: Vec2, cb: Vec2, hb: Vec2) -> Option<Contact> {
    let d = cb - ca;
    let ox = ha.x + hb.x - d.x.abs();
    let oy = ha.y + hb.y - d.y.abs();
    if ox <= 0.0 || oy <= 0.0 {
        return None;
    }
    // Separate along the axis of least penetration.
    Some(if ox < oy {
        Contact { normal: Vec2::new(sign_or_one(d.x), 0.0), penetration: ox }
    } else {
        Contact { normal: Vec2::new(0.0, sign_or_one(d.y)), penetration: oy }
    })
}

fn circle_circle(ca: Vec2, ra: f32, cb: Vec2, rb: f32) -> Option<Contact> {
    let d = cb - ca;
    let r = ra + rb;
    let dist2 = d.length_squared();
    if dist2 >= r * r {
        return None;
    }
    let dist = dist2.sqrt();
    // Concentric circles: any direction separates them; pick one deterministically.
    let normal = if dist > 1e-6 { d / dist } else { Vec2::new(1.0, 0.0) };
    Some(Contact { normal, penetration: r - dist })
}

/// `a` is the box, `b` the circle; the normal points from the box towards the circle.
fn box_circle(cbox: Vec2, half: Vec2, cc: Vec2, r: f32) -> Option<Contact> {
    let local = cc - cbox;
    let clamped = local.clamp(-half, half);
    let diff = local - clamped;
    let dist2 = diff.length_squared();
    if dist2 > 1e-12 {
        // Circle centre outside the box.
        if dist2 >= r * r {
            return None;
        }
        let dist = dist2.sqrt();
        return Some(Contact { normal: diff / dist, penetration: r - dist });
    }
    // Centre inside the box: leave through the nearest face.
    let dx = half.x - local.x.abs();
    let dy = half.y - local.y.abs();
    Some(if dx < dy {
        Contact { normal: Vec2::new(sign_or_one(local.x), 0.0), penetration: dx + r }
    } else {
        Contact { normal: Vec2::new(0.0, sign_or_one(local.y)), penetration: dy + r }
    })
}

pub fn collide(a: &Shape, ca: Vec2, b: &Shape, cb: Vec2) -> Option<Contact> {
    match (*a, *b) {
        (Shape::Box { half: ha }, Shape::Box { half: hb }) => box_box(ca, ha, cb, hb),
        (Shape::Circle { radius: ra }, Shape::Circle { radius: rb }) => circle_circle(ca, ra, cb, rb),
        (Shape::Box { half }, Shape::Circle { radius }) => box_circle(ca, half, cb, radius),
        (Shape::Circle { radius }, Shape::Box { half }) => {
            box_circle(cb, half, ca, radius).map(|c| Contact { normal: -c.normal, ..c })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: fn(f32, f32) -> Shape = |w, h| Shape::Box { half: Vec2::new(w / 2.0, h / 2.0) };
    const C: fn(f32) -> Shape = |r| Shape::Circle { radius: r };

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    fn approx(a: Vec2, b: Vec2) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn box_box_overlap_picks_the_least_penetration_axis() {
        // 10x10 boxes, b is 8 to the right and 3 down: overlap 2 in x, 7 in y -> separate along x
        let c = collide(&B(10.0, 10.0), v(0.0, 0.0), &B(10.0, 10.0), v(8.0, 3.0)).unwrap();
        assert_eq!(c.normal, v(1.0, 0.0));
        assert!((c.penetration - 2.0).abs() < 1e-5);
        // mostly stacked vertically -> along y, normal points down (+y) from a to b
        let c = collide(&B(10.0, 10.0), v(0.0, 0.0), &B(10.0, 10.0), v(1.0, 9.0)).unwrap();
        assert_eq!(c.normal, v(0.0, 1.0));
        assert!((c.penetration - 1.0).abs() < 1e-5);
    }

    #[test]
    fn box_box_touching_or_apart_is_not_a_collision() {
        assert!(collide(&B(10.0, 10.0), v(0.0, 0.0), &B(10.0, 10.0), v(10.0, 0.0)).is_none(), "touching edges");
        assert!(collide(&B(10.0, 10.0), v(0.0, 0.0), &B(10.0, 10.0), v(11.0, 0.0)).is_none());
        assert!(collide(&B(10.0, 10.0), v(0.0, 0.0), &B(10.0, 10.0), v(9.0, 11.0)).is_none());
    }

    #[test]
    fn box_box_normal_is_antisymmetric() {
        let (a, b) = (v(0.0, 0.0), v(7.0, 2.0));
        let ab = collide(&B(10.0, 10.0), a, &B(10.0, 10.0), b).unwrap();
        let ba = collide(&B(10.0, 10.0), b, &B(10.0, 10.0), a).unwrap();
        assert_eq!(ab.normal, -ba.normal);
        assert_eq!(ab.penetration, ba.penetration);
    }

    #[test]
    fn identical_centres_still_give_a_valid_normal() {
        let c = collide(&B(4.0, 4.0), v(1.0, 1.0), &B(4.0, 4.0), v(1.0, 1.0)).unwrap();
        assert!((c.normal.length() - 1.0).abs() < 1e-6 && c.penetration > 0.0);
        let c = collide(&C(3.0), v(0.0, 0.0), &C(3.0), v(0.0, 0.0)).unwrap();
        assert!((c.normal.length() - 1.0).abs() < 1e-6 && (c.penetration - 6.0).abs() < 1e-5);
    }

    #[test]
    fn circle_circle() {
        // distance 10 == r1 + r2: touching, not overlapping
        assert!(collide(&C(5.0), v(0.0, 0.0), &C(5.0), v(6.0, 8.0)).is_none());
        let c = collide(&C(5.0), v(0.0, 0.0), &C(5.0), v(3.0, 4.0)).unwrap(); // distance 5, overlap 5
        assert!(approx(c.normal, v(0.6, 0.8)) && (c.penetration - 5.0).abs() < 1e-4);
    }

    #[test]
    fn box_circle_centre_outside_face_and_corner() {
        // circle left of the box's right face region: centre at x=7 (box half 5), radius 3 -> overlaps by 1
        let c = collide(&B(10.0, 10.0), v(0.0, 0.0), &C(3.0), v(7.0, 0.0)).unwrap();
        assert!(approx(c.normal, v(1.0, 0.0)) && (c.penetration - 1.0).abs() < 1e-4);
        // near the corner (5,5): centre (7,7) distance sqrt(8)=2.83 < 3
        let c = collide(&B(10.0, 10.0), v(0.0, 0.0), &C(3.0), v(7.0, 7.0)).unwrap();
        assert!(approx(c.normal, v(1.0, 1.0).normalize()));
        assert!((c.penetration - (3.0 - 8f32.sqrt())).abs() < 1e-4);
        // same corner but too far: distance sqrt(2*3.5^2)=4.95 > 3
        assert!(collide(&B(10.0, 10.0), v(0.0, 0.0), &C(3.0), v(8.5, 8.5)).is_none());
    }

    #[test]
    fn box_circle_centre_inside_leaves_through_nearest_face() {
        let c = collide(&B(10.0, 10.0), v(0.0, 0.0), &C(2.0), v(4.0, 0.0)).unwrap();
        // 1 from the right face -> penetration 1 + radius 2
        assert!(approx(c.normal, v(1.0, 0.0)) && (c.penetration - 3.0).abs() < 1e-4);
        let c = collide(&B(10.0, 10.0), v(0.0, 0.0), &C(2.0), v(0.5, -4.5)).unwrap();
        assert!(approx(c.normal, v(0.0, -1.0)) && (c.penetration - 2.5).abs() < 1e-4);
    }

    #[test]
    fn circle_box_is_the_mirror_of_box_circle() {
        let bc = collide(&B(10.0, 10.0), v(0.0, 0.0), &C(3.0), v(7.0, 0.0)).unwrap();
        let cb = collide(&C(3.0), v(7.0, 0.0), &B(10.0, 10.0), v(0.0, 0.0)).unwrap();
        assert!(approx(cb.normal, -bc.normal) && (cb.penetration - bc.penetration).abs() < 1e-6);
    }

    #[test]
    fn bounds_and_point_containment() {
        assert_eq!(bounds(&B(10.0, 4.0), v(1.0, 1.0)), (v(-4.0, -1.0), v(6.0, 3.0)));
        assert_eq!(bounds(&C(2.0), v(0.0, 0.0)), (v(-2.0, -2.0), v(2.0, 2.0)));
        assert!(contains_point(&B(10.0, 10.0), v(0.0, 0.0), v(5.0, -5.0)), "edges count as inside");
        assert!(!contains_point(&B(10.0, 10.0), v(0.0, 0.0), v(5.1, 0.0)));
        assert!(contains_point(&C(5.0), v(0.0, 0.0), v(3.0, 4.0)));
        assert!(!contains_point(&C(5.0), v(0.0, 0.0), v(4.0, 4.0)));
    }
}
