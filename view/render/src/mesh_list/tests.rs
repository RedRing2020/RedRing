//! 重ねて描くメッシュの試験

use super::part_lines::{LINE_STRIP_RESTART, line_strip_indices, line_vertices};
use super::{SharedByColor, color_key};

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GLASS: [f32; 4] = [0.5, 0.5, 0.5, 0.4];

/// 色と、その色の値（作った順の番号）と、その色を使うメッシュの数（値の順）
fn entries(shared: &SharedByColor<usize>) -> Vec<([f32; 4], usize, usize)> {
    let mut entries: Vec<_> = shared
        .iter()
        .map(|(color, &value)| (color, value, shared.entries[&color_key(color)].1))
        .collect();
    entries.sort_by_key(|&(_, value, _)| value);
    entries
}

/// 呼ぶたびに次の番号を返す、値の作り方
fn numbering() -> impl FnMut() -> usize {
    let mut made = 0;
    move || {
        made += 1;
        made
    }
}

#[test]
fn meshes_of_the_same_color_share_one_value_until_the_last_is_released() {
    let mut shared = SharedByColor::default();
    let mut make = numbering();
    shared.acquire(RED, &mut make);
    shared.acquire(RED, &mut make);
    shared.acquire(GLASS, &mut make);
    assert_eq!(entries(&shared), vec![(RED, 1, 2), (GLASS, 2, 1)]);
    assert_eq!(shared.get(RED), Some(&1));
    shared.release(RED);
    assert_eq!(entries(&shared), vec![(RED, 1, 1), (GLASS, 2, 1)]);
    shared.release(RED);
    assert_eq!(shared.get(RED), None);
    assert_eq!(entries(&shared), vec![(GLASS, 2, 1)]);
    // 使わなくなった色をもう一度使うと、値を作り直す
    shared.acquire(RED, &mut make);
    assert_eq!(shared.get(RED), Some(&3));
}

#[test]
fn replacing_a_mesh_keeps_the_value_of_the_same_color_and_moves_to_another_color() {
    let mut shared = SharedByColor::default();
    let mut make = numbering();
    // 差し替えは、新しい色を数えてから前の色を減らす
    shared.acquire(RED, &mut make);
    shared.acquire(RED, &mut make);
    shared.release(RED);
    assert_eq!(entries(&shared), vec![(RED, 1, 1)]);
    shared.acquire(GLASS, &mut make);
    shared.release(RED);
    assert_eq!(entries(&shared), vec![(GLASS, 2, 1)]);
}

#[test]
fn recoloring_meshes_makes_the_new_color_once_and_drops_the_old_after_the_last() {
    let mut shared = SharedByColor::default();
    let mut make = numbering();
    for _ in 0..3 {
        shared.acquire(RED, &mut make);
    }
    // メッシュごとに、新しい色を数えてから前の色を減らす（`set_color`）
    for remaining in (0..3).rev() {
        shared.acquire(GLASS, &mut make);
        shared.release(RED);
        let red = (remaining > 0).then_some((RED, 1, remaining));
        let glass = (GLASS, 2, 3 - remaining);
        assert_eq!(
            entries(&shared),
            red.into_iter().chain([glass]).collect::<Vec<_>>()
        );
    }
}

#[test]
fn line_strips_are_separated_by_the_restart_index() {
    assert_eq!(
        line_strip_indices(&[0, 2, 5], 7),
        vec![0, 1, LINE_STRIP_RESTART, 2, 3, 4, LINE_STRIP_RESTART, 5, 6]
    );
    assert_eq!(line_strip_indices(&[0], 2), vec![0, 1]);
}

#[test]
fn the_distance_along_each_line_starts_again_at_zero() {
    let points = [
        [0.0, 0.0, 0.0],
        [3.0, 4.0, 0.0],
        [3.0, 4.0, 2.0],
        [1.0, 1.0, 1.0],
        [1.0, 1.0, 2.0],
    ];
    let distances: Vec<f32> = line_vertices(&points, &[0, 3])
        .iter()
        .map(|vertex| vertex[3])
        .collect();
    assert_eq!(distances, vec![0.0, 5.0, 7.0, 0.0, 1.0]);
}
