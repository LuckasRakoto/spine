use super::*;
use super::{drawing::*};

#[test]
fn gear_outline_has_four_points_per_tooth_inside_the_unit_square() {
    let pts = gear_points(8, 0.42, 0.31);
    assert_eq!(pts.len(), 32);
    assert!(pts.iter().all(|&(x, y)| (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y)));
    let radii: Vec<f32> = pts.iter().map(|&(x, y)| ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt()).collect();
    assert!(radii.iter().all(|r| (*r - 0.42).abs() < 1e-4 || (*r - 0.31).abs() < 1e-4));
}

#[test]
fn crescent_is_a_closed_outline_outside_the_inner_circle() {
    let pts = crescent_points(24);
    assert!(pts.len() > 40);
    assert!(pts.iter().all(|&(x, y)| (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y)));
    // Every point lies on the outer circle or on the inner circle (the cut).
    for &(x, y) in &pts {
        let on_outer = (((x - 0.47).powi(2) + (y - 0.53).powi(2)).sqrt() - 0.32).abs() < 1e-3;
        let on_inner = (((x - 0.63).powi(2) + (y - 0.39).powi(2)).sqrt() - 0.27).abs() < 1e-3;
        assert!(on_outer || on_inner);
    }
    // The cut side must bulge toward the outer centre (that's what makes it a crescent):
    // inner-arc points are inside the outer circle.
    let inner_arc: Vec<_> = pts.iter().filter(|&&(x, y)| (((x - 0.63).powi(2) + (y - 0.39).powi(2)).sqrt() - 0.27).abs() < 1e-3).collect();
    assert!(inner_arc.iter().all(|&&(x, y)| ((x - 0.47).powi(2) + (y - 0.53).powi(2)).sqrt() <= 0.3201));
}

#[test]
fn angle_difference_wraps() {
    assert!((angle_diff(0.1, TAU - 0.1) - 0.2).abs() < 1e-5);
    assert!((angle_diff(PI, 0.0).abs() - PI).abs() < 1e-5);
}
