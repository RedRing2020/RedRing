//! STLローダーのテスト

use geo_contracts::{
    Triangle3DBoundaryAccess, TriangleMesh3DConstructor, TriangleMesh3DProperties,
    TriangleMesh3DTriangleAccess,
};
use geo_io::stl;
use geo_primitives::{Point3D, TriangleMesh3D};
use std::io::Write;
use std::ops::ControlFlow;
use tempfile::NamedTempFile;

/// 進み具合を見ずに、いつも続けると返す
fn keep_going(_done: u64, _total: u64) -> ControlFlow<()> {
    ControlFlow::Continue(())
}

/// 同じ 3 頂点の三角形を `count` 個並べた Binary STL のバイト列
fn binary_stl(count: u32) -> Vec<u8> {
    let mut bytes = vec![0u8; 80];
    bytes.extend_from_slice(&count.to_le_bytes());
    for _ in 0..count {
        bytes.extend_from_slice(&[0u8; 12]);
        for vertex in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for value in vertex {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        bytes.extend_from_slice(&[0u8; 2]);
    }
    bytes
}

/// 同じ 3 頂点の三角形を `count` 個並べた ASCII STL のテキスト
fn ascii_stl(count: usize) -> String {
    let facet = "  facet normal 0 0 1\n    outer loop\n      vertex 0 0 0\n      vertex 1 0 0\n      vertex 0 1 0\n    endloop\n  endfacet\n";
    format!("solid test\n{}endsolid test\n", facet.repeat(count))
}

/// バイト列 `bytes` を書いた一時ファイル
fn temporary_file(bytes: &[u8]) -> NamedTempFile {
    let mut file = NamedTempFile::new().unwrap();
    file.write_all(bytes).unwrap();
    file
}

#[test]
fn reading_reports_the_bytes_read_and_stops_when_told_to() {
    // 進み具合を知らせる区切り（4096 個）を超える数の三角形
    const TRIANGLES: usize = 5000;
    let binary = binary_stl(TRIANGLES as u32);
    let ascii = ascii_stl(TRIANGLES);
    for (name, bytes) in [("binary", binary.as_slice()), ("ascii", ascii.as_bytes())] {
        let file = temporary_file(bytes);
        let total = bytes.len() as u64;

        let mut reported = Vec::new();
        let mesh: TriangleMesh3D<f64> = stl::load_stl(file.path(), &mut |done, all| {
            reported.push((done, all));
            ControlFlow::Continue(())
        })
        .unwrap();
        assert_eq!(mesh.triangle_count(), TRIANGLES, "{name}");
        let [(done, all)] = reported[..] else {
            panic!("{name}: the progress is reported once per 4096 triangles: {reported:?}");
        };
        assert_eq!(all, total, "{name}");
        assert!(0 < done && done < total, "{name}: {done}");

        let stopped = stl::load_stl::<f64>(file.path(), &mut |_, _| ControlFlow::Break(()));
        assert!(
            matches!(stopped, Err(geo_io::StlError::Cancelled)),
            "{name}: {stopped:?}"
        );
    }
}

#[test]
fn test_ascii_stl_roundtrip() {
    // シンプルな三角形メッシュを作成
    let vertices = vec![
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
        Point3D::new(0.0, 1.0, 0.0),
    ];
    let indices = vec![[0, 1, 2]];

    let original_mesh = TriangleMesh3D::new(vertices, indices).unwrap();

    // 一時ファイルに保存
    let temp_file = NamedTempFile::new().unwrap();
    stl::save_ascii_stl(&original_mesh, temp_file.path()).unwrap();

    // 読み込み
    let loaded_mesh: TriangleMesh3D<f64> =
        stl::load_ascii_stl(temp_file.path(), &mut keep_going).unwrap();

    // 検証
    assert_eq!(loaded_mesh.triangle_count(), 1);
    assert_eq!(loaded_mesh.vertex_count(), 3); // 重複頂点がマージされる

    let triangle = loaded_mesh.triangle(0).unwrap();
    let va = triangle.vertex_a();
    let vb = triangle.vertex_b();
    let vc = triangle.vertex_c();
    assert_eq!(va, Point3D::new(0.0, 0.0, 0.0));
    assert_eq!(vb, Point3D::new(1.0, 0.0, 0.0));
    assert_eq!(vc, Point3D::new(0.0, 1.0, 0.0));
}

#[test]
fn test_ascii_stl_manual_content() {
    // 手動でSTLコンテンツを作成
    let stl_content = r#"solid test
  facet normal 0 0 1
    outer loop
      vertex 0.0 0.0 0.0
      vertex 1.0 0.0 0.0
      vertex 0.0 1.0 0.0
    endloop
  endfacet
endsolid test
"#;

    let mut temp_file = NamedTempFile::new().unwrap();
    temp_file.write_all(stl_content.as_bytes()).unwrap();

    let mesh: TriangleMesh3D<f64> = stl::load_ascii_stl(temp_file.path(), &mut keep_going).unwrap();

    assert_eq!(mesh.triangle_count(), 1);
    assert_eq!(mesh.vertex_count(), 3);

    let triangle = mesh.triangle(0).unwrap();
    let va = triangle.vertex_a();
    let vb = triangle.vertex_b();
    let vc = triangle.vertex_c();
    assert_eq!(va, Point3D::new(0.0, 0.0, 0.0));
    assert_eq!(vb, Point3D::new(1.0, 0.0, 0.0));
    assert_eq!(vc, Point3D::new(0.0, 1.0, 0.0));
}

#[test]
fn test_quad_mesh_ascii_stl() {
    // 四角形を2つの三角形で構成
    let vertices = vec![
        Point3D::new(0.0, 0.0, 0.0), // 0
        Point3D::new(1.0, 0.0, 0.0), // 1
        Point3D::new(1.0, 1.0, 0.0), // 2
        Point3D::new(0.0, 1.0, 0.0), // 3
    ];
    let indices = vec![
        [0, 1, 2], // 下三角形
        [0, 2, 3], // 上三角形
    ];

    let original_mesh = TriangleMesh3D::new(vertices, indices).unwrap();

    let temp_file = NamedTempFile::new().unwrap();
    stl::save_ascii_stl(&original_mesh, temp_file.path()).unwrap();

    let loaded_mesh: TriangleMesh3D<f64> =
        stl::load_ascii_stl(temp_file.path(), &mut keep_going).unwrap();

    assert_eq!(loaded_mesh.triangle_count(), 2);
    assert_eq!(loaded_mesh.vertex_count(), 4);
}

#[test]
fn test_empty_stl() {
    let empty_mesh = TriangleMesh3D::<f64>::new(Vec::new(), Vec::new()).unwrap();

    let temp_file = NamedTempFile::new().unwrap();
    stl::save_ascii_stl(&empty_mesh, temp_file.path()).unwrap();

    let loaded_mesh: TriangleMesh3D<f64> =
        stl::load_ascii_stl(temp_file.path(), &mut keep_going).unwrap();

    assert_eq!(loaded_mesh.triangle_count(), 0);
    assert_eq!(loaded_mesh.vertex_count(), 0);
    assert!(loaded_mesh.is_empty());
}

#[test]
fn test_load_stl_auto_detection() {
    // ASCII STLファイルの自動判定テスト
    let stl_content = r#"solid test
  facet normal 0 0 1
    outer loop
      vertex 0.0 0.0 0.0
      vertex 1.0 0.0 0.0
      vertex 0.0 1.0 0.0
    endloop
  endfacet
endsolid test
"#;

    let mut temp_file = NamedTempFile::new().unwrap();
    temp_file.write_all(stl_content.as_bytes()).unwrap();

    // 自動判定で読み込み
    let mesh: TriangleMesh3D<f64> = stl::load_stl(temp_file.path(), &mut keep_going).unwrap();

    assert_eq!(mesh.triangle_count(), 1);
    assert_eq!(mesh.vertex_count(), 3);
}

#[test]
fn reading_exactly_one_interval_of_triangles_reports_the_bytes_up_to_its_last_triangle() {
    // 進み具合を知らせる区切りと同じ数の三角形
    const TRIANGLES: usize = 4096;
    const ASCII_END: &str = "endsolid test\n";
    let lf = ascii_stl(TRIANGLES);
    let crlf = lf.replace('\n', "\r\n");
    let cases = [
        // Binary は最後の三角形で読み終わる
        ("binary", binary_stl(TRIANGLES as u32), 0),
        // ASCII は、最後の三角形の後に終わりの行が残る
        ("ascii lf", lf.into_bytes(), ASCII_END.len()),
        ("ascii crlf", crlf.into_bytes(), ASCII_END.len() + 1),
    ];
    for (name, bytes, rest) in cases {
        let file = temporary_file(&bytes);
        let total = bytes.len() as u64;

        let mut reported = Vec::new();
        let mesh: TriangleMesh3D<f64> = stl::load_stl(file.path(), &mut |done, all| {
            reported.push((done, all));
            ControlFlow::Continue(())
        })
        .unwrap();
        assert_eq!(mesh.triangle_count(), TRIANGLES, "{name}");
        assert_eq!(reported, [(total - rest as u64, total)], "{name}");
    }
}
