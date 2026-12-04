//! 逆オフセット形状を作るときのメモリの山（割り当てを数える割り当て器で測る）
//!
//! 割り当て器はこの試験の実行ファイルだけで使う（ほかの試験の速さを変えない）。割り当ては実行ファイルの中で数えるため、
//! この実行ファイルの試験は、測る試験 1 つだけにする。

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use cam_algorithms::{CutterShape, InverseOffsetShape};
use geo_algorithms::{Point3D, TriangleMesh3D};
use geo_contracts::{TriangleMesh3DConstructor, TriangleMesh3DProperties};

/// 使っている大きさと、測り始めてからの最大を数える割り当て器
struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: 受け取った割り当ての条件をそのまま System に渡す
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            let current = CURRENT.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(current, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `alloc` で System から得た領域を、同じ条件で返す
        unsafe { System.dealloc(pointer, layout) };
        CURRENT.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// 一辺 `count` の格子の、尾根と谷のある地形（三角形は 2 × `count`²）
fn terrain(count: usize) -> TriangleMesh3D<f64> {
    let mut vertices = Vec::with_capacity((count + 1) * (count + 1));
    for j in 0..=count {
        for i in 0..=count {
            let (x, y) = (i as f64 * 0.1, j as f64 * 0.1);
            vertices.push(Point3D::new(
                x,
                y,
                3.0 * (x / 2.0).sin() + 2.0 * (y / 3.0).cos(),
            ));
        }
    }
    let at = |i: usize, j: usize| j * (count + 1) + i;
    let mut triangles = Vec::with_capacity(2 * count * count);
    for j in 0..count {
        for i in 0..count {
            triangles.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
            triangles.push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
    }
    TriangleMesh3D::new(vertices, triangles).unwrap()
}

/// 形状から逆オフセット形状を作る間の、形状を除いたメモリの山の、三角形 1 つあたりのバイト数
fn peak_bytes_per_triangle(mesh: &TriangleMesh3D<f64>, shape: CutterShape) -> f64 {
    let triangles = mesh.indices().len();
    let before = CURRENT.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let cutter = InverseOffsetShape::new(mesh, shape).unwrap();
    let peak = PEAK.load(Ordering::Relaxed) - before;
    let kept = CURRENT.load(Ordering::Relaxed) - before;
    drop(cutter);
    eprintln!(
        "{shape:?}: {triangles} triangles, peak {:.1} B/triangle, kept {:.1} B/triangle",
        peak as f64 / triangles as f64,
        kept as f64 / triangles as f64
    );
    peak as f64 / triangles as f64
}

#[test]
fn building_the_inverse_offset_shape_keeps_the_memory_peak_per_triangle_bounded() {
    let mesh = terrain(200);
    for shape in [
        CutterShape::Ball { radius: 3.0 },
        CutterShape::Flat { radius: 3.0 },
    ] {
        // 辺・頂点の要素ごとに円柱面・球面と範囲の向きの並びを持っていたときは、約 1,170 バイト（今は約 470 バイト）
        let peak = peak_bytes_per_triangle(&mesh, shape);
        assert!(peak < 600.0, "{peak}");
    }
}
