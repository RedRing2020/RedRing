use super::brep_edge_lines;
use crate::product_shape::test_fixtures::{
    cube_brep, cylinder_brep, cylinder_with_retraced_edges_brep,
};

/// 稜線を分ける、粗い許容弦誤差（mm）
const COARSE_CHORD_TOLERANCE: f64 = 0.05;
/// 稜線を分ける、細かい許容弦誤差（mm）
const FINE_CHORD_TOLERANCE: f64 = 0.001;
/// 点が円の上にあるかを確かめる、距離の許容差（mm。浮動小数点の丸めの分）
const ON_CIRCLE_TOLERANCE: f64 = 1.0e-9;

#[test]
fn every_edge_of_a_cube_becomes_a_line_between_its_vertices() {
    let (lines, failed) = brep_edge_lines(&cube_brep(), COARSE_CHORD_TOLERANCE);
    assert_eq!(failed, 0);
    let polylines: Vec<_> = lines.polylines().collect();
    assert_eq!(polylines.len(), 12);
    for polyline in polylines {
        assert_eq!(polyline.len(), 2);
        assert!((polyline[0].distance_to(polyline[1]) - 10.0).abs() < ON_CIRCLE_TOLERANCE);
    }
}

#[test]
fn a_finer_tolerance_divides_a_circle_into_more_points_on_the_circle() {
    let brep = cylinder_brep();
    let counts = [COARSE_CHORD_TOLERANCE, FINE_CHORD_TOLERANCE].map(|tolerance| {
        let (lines, failed) = brep_edge_lines(&brep, tolerance);
        assert_eq!(failed, 0);
        let polylines: Vec<_> = lines.polylines().collect();
        assert_eq!(polylines.len(), 2);
        for polyline in &polylines {
            // 閉じた円は、同じ頂点で始まり、同じ頂点で終わる
            assert_eq!(polyline.first(), polyline.last());
            for point in *polyline {
                let radius = point.x().hypot(point.y());
                assert!((radius - 10.0).abs() < ON_CIRCLE_TOLERANCE, "{point:?}");
            }
        }
        polylines
            .iter()
            .map(|polyline| polyline.len())
            .sum::<usize>()
    });
    assert!(counts[1] > counts[0], "{counts:?}");
}

#[test]
fn edges_used_only_by_one_face_are_not_lines() {
    // 継ぎ目の稜線・面を横切って行って戻る稜線は、同じ 1 つの面だけが使うので線にせず、上下の円弧だけを線にする
    let (lines, failed) =
        brep_edge_lines(&cylinder_with_retraced_edges_brep(), COARSE_CHORD_TOLERANCE);
    assert_eq!(failed, 0);
    let polylines: Vec<_> = lines.polylines().collect();
    assert_eq!(polylines.len(), 4);
    for polyline in polylines {
        assert!(polyline.len() > 2);
        for point in polyline {
            let radius = point.x().hypot(point.y());
            assert!((radius - 10.0).abs() < ON_CIRCLE_TOLERANCE, "{point:?}");
        }
    }
}
