use cam_core::{ArcDirection, PathGeometry, PathSegment, ToolPath};
use geo_algorithms::{
    CircularArcDirection, CircularArcPolylineOptions, LineSegment3D, LineSegment3DConstructor,
    Scalar, circular_arc_to_polyline,
};

use crate::constants::MIN_ARC_CHORD_TOLERANCE;
use crate::error::SimulationError;

/// 円弧の弦の許容誤差 `arc_chord_tolerance_mm` が、有限で下限以上か
pub(crate) fn is_valid_arc_chord_tolerance(arc_chord_tolerance_mm: f64) -> bool {
    arc_chord_tolerance_mm.is_finite() && arc_chord_tolerance_mm >= MIN_ARC_CHORD_TOLERANCE
}

/// ToolPathから線分セグメントを抽出し、切削フラグ付きで返す。
///
/// Arc は、弦の許容誤差 `arc_chord_tolerance_mm` だけで分割数を決めて polyline 近似して展開する。
///
/// # Errors
///
/// 弦の許容誤差が有限でない・下限より小さい場合（分ける前に断る）。
pub fn collect_toolpath_line_segments<T: Scalar>(
    toolpath: &ToolPath<T>,
    arc_chord_tolerance_mm: f64,
) -> Result<Vec<(LineSegment3D<T>, bool)>, SimulationError> {
    if !is_valid_arc_chord_tolerance(arc_chord_tolerance_mm) {
        return Err(SimulationError::InvalidArcChordTolerance);
    }
    Ok(collect_toolpath_line_segments_with_arc_options(
        toolpath,
        CircularArcPolylineOptions::new(arc_chord_tolerance_mm)
            .without_max_angle_step()
            .without_max_divisions(),
    ))
}

/// ToolPathから線分セグメントを抽出し、切削フラグ付きで返す。
///
/// Arc の polyline 近似設定を呼び出し側から明示したい用途向けの入口。
pub fn collect_toolpath_line_segments_with_arc_options<T: Scalar>(
    toolpath: &ToolPath<T>,
    arc_options: CircularArcPolylineOptions,
) -> Vec<(LineSegment3D<T>, bool)> {
    let mut out = Vec::new();

    for segment in &toolpath.approach_segments {
        push_path_segment_lines(segment, false, arc_options, &mut out);
    }

    for contour in &toolpath.contour_levels {
        for segment in &contour.segments {
            push_path_segment_lines(segment, segment.is_cutting(), arc_options, &mut out);
        }
    }

    for segment in &toolpath.retract_segments {
        push_path_segment_lines(segment, false, arc_options, &mut out);
    }

    out
}

fn push_path_segment_lines<T: Scalar>(
    segment: &PathSegment<T>,
    is_cutting: bool,
    arc_options: CircularArcPolylineOptions,
    out: &mut Vec<(LineSegment3D<T>, bool)>,
) {
    match segment.geometry {
        PathGeometry::Line { end } => {
            if let Some(line_segment) = LineSegment3D::new(segment.start, end) {
                out.push((line_segment, is_cutting));
            }
        }
        PathGeometry::Arc {
            end,
            center,
            direction,
        } => {
            let direction = match direction {
                ArcDirection::Clockwise => CircularArcDirection::Clockwise,
                ArcDirection::CounterClockwise => CircularArcDirection::CounterClockwise,
            };
            for line in circular_arc_to_polyline(segment.start, end, center, direction, arc_options)
            {
                out.push((line, is_cutting));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{collect_toolpath_line_segments, collect_toolpath_line_segments_with_arc_options};
    use cam_core::{
        ArcDirection, ContourLevelPath, CuttingDirection, PathSegment, SegmentType, ToolPath,
    };
    use geo_algorithms::{CircularArcPolylineOptions, Point3D};

    use crate::ARC_CHORD_TOLERANCE;
    use crate::constants::MIN_ARC_CHORD_TOLERANCE;
    use crate::error::SimulationError;

    #[test]
    fn collect_toolpath_line_segments_expands_arc_and_keeps_flags() {
        let cutting_arc = PathSegment {
            start: Point3D::new(1.0_f64, 0.0, 0.0),
            geometry: cam_core::PathGeometry::Arc {
                end: Point3D::new(0.0_f64, 1.0, 0.0),
                center: Point3D::new(0.0_f64, 0.0, 0.0),
                direction: ArcDirection::CounterClockwise,
            },
            segment_type: SegmentType::Cutting { feed_rate: 100.0 },
            ext_attributes: Vec::new(),
        };

        let toolpath = ToolPath::new(
            "tool".to_string(),
            CuttingDirection::Down,
            Vec::new(),
            vec![ContourLevelPath::new(0, 0.0, vec![cutting_arc])],
            Vec::new(),
        );

        let segments = collect_toolpath_line_segments(&toolpath, ARC_CHORD_TOLERANCE).unwrap();

        assert!(!segments.is_empty());
        assert!(segments.iter().all(|(_, is_cutting)| *is_cutting));
    }

    #[test]
    fn collect_toolpath_line_segments_rejects_tolerances_below_the_lower_bound() {
        let cutting_arc = PathSegment {
            start: Point3D::new(1.5_f64, 0.0, 0.0),
            geometry: cam_core::PathGeometry::Arc {
                end: Point3D::new(-1.5_f64, 0.0, 0.0),
                center: Point3D::new(0.0_f64, 0.0, 0.0),
                direction: ArcDirection::CounterClockwise,
            },
            segment_type: SegmentType::Cutting { feed_rate: 100.0 },
            ext_attributes: Vec::new(),
        };
        let toolpath = ToolPath::new(
            "tool".to_string(),
            CuttingDirection::Down,
            Vec::new(),
            vec![ContourLevelPath::new(0, 0.0, vec![cutting_arc])],
            Vec::new(),
        );

        // 分ける前に断る（1e-15 は、分けると約 4 千万の区間になる）
        for tolerance in [1e-20, 1e-15, 0.0009, 0.0, -0.1, f64::NAN, f64::INFINITY] {
            assert_eq!(
                collect_toolpath_line_segments(&toolpath, tolerance),
                Err(SimulationError::InvalidArcChordTolerance)
            );
        }
        assert!(collect_toolpath_line_segments(&toolpath, MIN_ARC_CHORD_TOLERANCE).is_ok());
    }

    #[test]
    fn collect_toolpath_line_segments_with_arc_options_accepts_general_options() {
        let cutting_arc = PathSegment {
            start: Point3D::new(1.0_f64, 0.0, 0.0),
            geometry: cam_core::PathGeometry::Arc {
                end: Point3D::new(0.0_f64, 1.0, 0.0),
                center: Point3D::new(0.0_f64, 0.0, 0.0),
                direction: ArcDirection::CounterClockwise,
            },
            segment_type: SegmentType::Cutting { feed_rate: 100.0 },
            ext_attributes: Vec::new(),
        };

        let toolpath = ToolPath::new(
            "tool".to_string(),
            CuttingDirection::Down,
            Vec::new(),
            vec![ContourLevelPath::new(0, 0.0, vec![cutting_arc])],
            Vec::new(),
        );

        let segments = collect_toolpath_line_segments_with_arc_options(
            &toolpath,
            CircularArcPolylineOptions::new(ARC_CHORD_TOLERANCE),
        );

        assert!(!segments.is_empty());
        assert!(segments.iter().all(|(_, is_cutting)| *is_cutting));
    }
}
