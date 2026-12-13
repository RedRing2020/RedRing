use super::*;

mod broken_files;
mod conformance;
mod large_files;

/// STEP のバイト列 `bytes`（ファイルの名前 `file_name`）を、モデルの許容誤差 `model_tolerance` で終わりまで読む
fn read_step(
    bytes: &[u8],
    file_name: &str,
    model_tolerance: ModelTolerance,
    progress: &mut ReportProgress<'_>,
) -> Result<(ImportedShapes, StepImportReport), TaskFailure<StepImportError>> {
    let contents = read_contents(bytes, progress)?;
    build_shapes(contents, file_name, model_tolerance, progress)
}

/// STEP のバイト列を、進み具合を見ずに終わりまで読む
fn read_shells(
    bytes: &[u8],
    file_name: &str,
) -> Result<(ImportedShapes, StepImportReport), StepImportError> {
    read_step(bytes, file_name, ModelTolerance::DEFAULT, &mut |_| {
        ControlFlow::Continue(())
    })
    .map_err(|failure| match failure {
        TaskFailure::Failed(error) => error,
        TaskFailure::Cancelled => panic!("the reading is not cancelled"),
    })
}

/// エンティティの番号の印 `#` は `%` で書き、ここで直す（ソースコードの検査で、別の番号と見分けられないため）
pub(crate) fn step(data: &str) -> Vec<u8> {
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n{}\nENDSEC;\nEND-ISO-10303-21;\n",
        data.replace('%', "#")
    )
    .into_bytes()
}

/// mm とラジアンの文脈（%5）と、底の円と円錐の面の立体（%27）の表現（%28）
pub(crate) const PART: &str = "
%1=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));
%2=(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.));
%3=(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT());
%4=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),%1,'distance_accuracy_value','');
%5=(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((%4)) GLOBAL_UNIT_ASSIGNED_CONTEXT((%1,%2,%3)) REPRESENTATION_CONTEXT('',''));
%10=CARTESIAN_POINT('',(0.,0.,0.));
%11=DIRECTION('',(0.,0.,1.));
%12=DIRECTION('',(1.,0.,0.));
%13=AXIS2_PLACEMENT_3D('',%10,%11,%12);
%14=CIRCLE('',%13,10.);
%15=CARTESIAN_POINT('',(10.,0.,0.));
%16=VERTEX_POINT('',%15);
%17=EDGE_CURVE('',%16,%16,%14,.T.);
%18=ORIENTED_EDGE('',*,*,%17,.T.);
%19=EDGE_LOOP('',(%18));
%20=FACE_OUTER_BOUND('',%19,.T.);
%21=PLANE('',%13);
%22=ADVANCED_FACE('',(%20),%21,.T.);
%23=CONICAL_SURFACE('',%13,10.,0.5);
%25=FACE_BOUND('',%19,.F.);
%24=ADVANCED_FACE('',(%25),%23,.F.);
%26=CLOSED_SHELL('',(%22,%24));
%27=MANIFOLD_SOLID_BREP('cone solid',%26);
%28=ADVANCED_BREP_SHAPE_REPRESENTATION('part',(%27,%13),%5);
%40=PRODUCT('P1','cone part','',(%41));
%41=PRODUCT_CONTEXT('',%42,'mechanical');
%42=APPLICATION_CONTEXT('automotive design');
%43=PRODUCT_DEFINITION_FORMATION('','',%40);
%44=PRODUCT_DEFINITION('design','',%43,%45);
%45=PRODUCT_DEFINITION_CONTEXT('part definition',%42,'design');
%46=PRODUCT_DEFINITION_SHAPE('','',%44);
%47=SHAPE_DEFINITION_REPRESENTATION(%46,%48);
%48=SHAPE_REPRESENTATION('part',(%13),%5);
%49=SHAPE_REPRESENTATION_RELATIONSHIP('','',%48,%28);
";

/// 部品（%44）を 3 回使うアセンブリ（%52）: 項目で決める配置で x に 100、変換の演算子で y に 50、倍率 2 の
/// 変換の演算子（外す）
pub(crate) const ASSEMBLY: &str = "
%50=PRODUCT('A1','assembly','',(%41));
%51=PRODUCT_DEFINITION_FORMATION('','',%50);
%52=PRODUCT_DEFINITION('design','',%51,%45);
%54=PRODUCT_DEFINITION_SHAPE('','',%52);
%55=SHAPE_DEFINITION_REPRESENTATION(%54,%56);
%56=SHAPE_REPRESENTATION('assembly',(%13,%60),%5);
%60=AXIS2_PLACEMENT_3D('',%61,%11,%12);
%61=CARTESIAN_POINT('',(100.,0.,0.));
%62=NEXT_ASSEMBLY_USAGE_OCCURRENCE('NAUO1','instance 1','',%52,%44,$);
%63=PRODUCT_DEFINITION_SHAPE('','',%62);
%64=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(%65,%63);
%65=(REPRESENTATION_RELATIONSHIP('','',%48,%56) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(%66) SHAPE_REPRESENTATION_RELATIONSHIP());
%66=ITEM_DEFINED_TRANSFORMATION('','',%13,%60);
%70=NEXT_ASSEMBLY_USAGE_OCCURRENCE('NAUO2','instance 2','',%52,%44,$);
%71=PRODUCT_DEFINITION_SHAPE('','',%70);
%72=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(%73,%71);
%73=(REPRESENTATION_RELATIONSHIP('','',%48,%56) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(%74) SHAPE_REPRESENTATION_RELATIONSHIP());
%74=CARTESIAN_TRANSFORMATION_OPERATOR_3D('',%12,$,%75,1.,%11);
%75=CARTESIAN_POINT('',(0.,50.,0.));
%80=NEXT_ASSEMBLY_USAGE_OCCURRENCE('NAUO3','instance 3','',%52,%44,$);
%81=PRODUCT_DEFINITION_SHAPE('','',%80);
%82=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(%83,%81);
%83=(REPRESENTATION_RELATIONSHIP('','',%48,%56) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(%84) SHAPE_REPRESENTATION_RELATIONSHIP());
%84=CARTESIAN_TRANSFORMATION_OPERATOR_3D('',%12,$,%75,2.,%11);
";

/// 置いた所の、シェルと全体の配置と、根からの出現のエンティティの番号
pub(crate) struct Placed<'a> {
    pub(crate) shell: &'a ImportedShell,
    pub(crate) placement: SimilarityTransform3D<f64>,
    pub(crate) occurrences: Vec<u64>,
}

/// 読んだ形状を、置いた所ごとのシェルに広げる（根の出現から子の出現の配置を合成する。続けて、配置なしのルートの
/// 形状のシェル）
pub(crate) fn placed(shapes: &ImportedShapes) -> Vec<Placed<'_>> {
    fn walk<'a>(
        shapes: &'a ImportedShapes,
        occurrence: &ImportedOccurrence,
        parent: &SimilarityTransform3D<f64>,
        path: &[u64],
        out: &mut Vec<Placed<'a>>,
    ) {
        let placement = occurrence.placement.then(parent);
        let mut path = path.to_vec();
        path.extend(occurrence.source);
        let definition = &shapes.definitions[occurrence.definition];
        for &shell in &definition.shells {
            out.push(Placed {
                shell: &shapes.shells[shell],
                placement,
                occurrences: path.clone(),
            });
        }
        for child in &definition.occurrences {
            walk(shapes, child, &placement, &path, out);
        }
    }
    let identity = SimilarityTransform3D::identity();
    let mut out = Vec::new();
    for root in &shapes.roots {
        walk(shapes, root, &identity, &[], &mut out);
    }
    for &shell in &shapes.root_shells {
        out.push(Placed {
            shell: &shapes.shells[shell],
            placement: identity,
            occurrences: Vec::new(),
        });
    }
    out
}

fn origin_of(placed: &Placed<'_>) -> geo_algorithms::Point3D<f64> {
    placed
        .placement
        .apply_point(geo_algorithms::Point3D::new(0.0, 0.0, 0.0))
}

#[test]
fn a_part_placed_twice_has_one_definition_and_occurrences_with_their_placements() {
    let (shapes, report) =
        read_shells(&step(&(PART.to_string() + ASSEMBLY)), "assembly.step").unwrap();
    // 倍率 2 の出現は外す。置いたシェルは 2 つ
    assert_eq!(report.shells, 2);
    assert_eq!(report.solids, 1);
    assert_eq!(report.skipped_occurrences, 1);
    // 部品の定義は、アセンブリと部品の 2 つ。部品のシェルは 1 つで、アセンブリの 2 つの出現が置く
    let [assembly, part] = shapes.definitions.as_slice() else {
        panic!("two definitions are read");
    };
    assert_eq!((assembly.product, part.product), (52, 44));
    assert_eq!(
        (assembly.name.as_str(), part.name.as_str()),
        ("assembly", "cone part")
    );
    assert!(assembly.shells.is_empty());
    assert_eq!(part.shells, vec![0]);
    assert_eq!(shapes.shells.len(), 1);
    let [root] = shapes.roots.as_slice() else {
        panic!("one root occurrence");
    };
    assert_eq!((root.definition, root.source), (0, None));
    let [first, second] = assembly.occurrences.as_slice() else {
        panic!("two occurrences are read");
    };
    assert_eq!((first.definition, second.definition), (1, 1));
    assert_eq!(
        (first.name.as_str(), second.name.as_str()),
        ("instance 1", "instance 2")
    );
    assert_eq!((first.source, second.source), (Some(62), Some(70)));
    // 出現の配置は、部品の座標からアセンブリの座標への変換のまま
    let [placed_first, placed_second] = placed(&shapes).try_into().ok().unwrap();
    assert!(
        origin_of(&placed_first).distance_to(geo_algorithms::Point3D::new(100.0, 0.0, 0.0))
            < 1.0e-9
    );
    assert!(
        origin_of(&placed_second).distance_to(geo_algorithms::Point3D::new(0.0, 50.0, 0.0))
            < 1.0e-9
    );
    assert_eq!(placed_first.occurrences, vec![62]);
    // 名前は立体の名前。製品の名前は属性に残す
    let shell = &shapes.shells[0];
    assert_eq!(shell.metadata.name.as_deref(), Some("cone solid"));
    assert_eq!(shell.metadata.custom[PRODUCT_NAME_KEY], "cone part");
    // 元の要素: ファイルの名前・B-rep の面の順の元の面（出現は、製品構造の出現が持つ）
    assert_eq!(shell.source.file_name, "assembly.step");
    assert!(shell.source.occurrences.is_empty());
    let mut faces = shell.source.faces.clone();
    faces.sort_unstable();
    assert_eq!(faces, vec![22, 24]);
}

#[test]
fn a_part_without_an_assembly_is_read_in_place_with_its_names() {
    let (shapes, report) = read_shells(&step(PART), "part.step").unwrap();
    assert_eq!(report.shells, 1);
    // 部品の定義を、根の出現で配置なしに置く
    assert_eq!(shapes.definitions.len(), 1);
    assert_eq!(shapes.roots.len(), 1);
    let [placed] = placed(&shapes).try_into().ok().unwrap();
    assert!(origin_of(&placed).distance_to(geo_algorithms::Point3D::new(0.0, 0.0, 0.0)) < 1.0e-9);
    let shell = placed.shell;
    assert!(placed.occurrences.is_empty());
    assert_eq!(shell.metadata.custom[SOLID_NAME_KEY], "cone solid");
    assert_eq!(shell.metadata.custom[PRODUCT_NAME_KEY], "cone part");
}

#[test]
fn a_shape_outside_the_product_structure_is_read_in_place() {
    // 製品のない立体だけのファイル（名前は立体の名前）
    let part = &PART[..PART.find("%40=").unwrap()];
    let (shapes, _) = read_shells(&step(part), "solid.step").unwrap();
    assert!(shapes.definitions.is_empty() && shapes.roots.is_empty());
    assert_eq!(shapes.root_shells, vec![0]);
    assert_eq!(
        shapes.shells[0].metadata.name.as_deref(),
        Some("cone solid")
    );
}

/// 製品 `name`（製品の定義は `definition`、番号は `first` から 3 つ）
fn product(first: u64, definition: u64, name: &str) -> String {
    format!(
        "%{first}=PRODUCT('{name}','{name}','',(%41));\n%{}=PRODUCT_DEFINITION_FORMATION('','',%{first});\n%{definition}=PRODUCT_DEFINITION('design','',%{},%45);\n",
        first + 1,
        first + 1
    )
}

#[test]
fn a_cyclic_assembly_stops_at_the_depth_limit() {
    // 根 R（%102）→ A（%112）→ B（%122）→ A ... の循環
    let data = PART.to_string()
        + &product(100, 102, "R")
        + &product(110, 112, "A")
        + &product(120, 122, "B")
        + "%130=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','r-a','',%102,%112,$);\n"
        + "%131=NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','a-b','',%112,%122,$);\n"
        + "%132=NEXT_ASSEMBLY_USAGE_OCCURRENCE('3','b-a','',%122,%112,$);\n";
    assert_eq!(
        read_shells(&step(&data), "cycle.step").err(),
        Some(StepImportError::Limit(StepImportLimit::AssemblyDepth))
    );
}

#[test]
fn a_cyclic_assembly_without_a_root_is_refused() {
    // 部品 P1（%44）は根。A（%112）→ B（%122）→ A の循環は、根からたどれない
    let data = PART.to_string()
        + &product(110, 112, "A")
        + &product(120, 122, "B")
        + "%131=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','a-b','',%112,%122,$);\n"
        + "%132=NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','b-a','',%122,%112,$);\n";
    assert_eq!(
        read_shells(&step(&data), "cycle.step").err(),
        Some(StepImportError::Limit(StepImportLimit::AssemblyDepth))
    );
}

#[test]
fn the_warnings_of_a_shared_assembly_are_counted_where_it_is_placed() {
    // 根 R（%302）が、倍率 2 の出現（外す）を持つアセンブリ（%52）を、配置のない出現で 2 か所に置く
    let data = PART.to_string()
        + ASSEMBLY
        + &product(300, 302, "R")
        + "%310=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','r-a 1','',%302,%52,$);\n"
        + "%311=NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','r-a 2','',%302,%52,$);\n";
    let (_, report) = read_shells(&step(&data), "shared.step").unwrap();
    assert_eq!(report.shells, 4);
    assert_eq!(report.unplaced_occurrences, 2);
    assert_eq!(report.skipped_occurrences, 2);
}

#[test]
fn broken_files_and_files_without_shapes_are_refused() {
    assert!(matches!(
        read_shells(b"ISO-10303-21;\nHEADER;", "broken.step").err(),
        Some(StepImportError::Syntax(_))
    ));
    let context = &PART[..PART.find("%10=").unwrap()];
    assert_eq!(
        read_shells(&step(context), "empty.step").err(),
        Some(StepImportError::NoShapes)
    );
}

/// 部品（%44）を 2 回使うアセンブリ（%152）: 関係の 1 つ目がアセンブリの表現で、z のまわりに 90 度回して x に 100
/// 動かす配置と、鏡映の変換の演算子（外す）
const ROTATED: &str = "
%150=PRODUCT('A2','rotated assembly','',(%41));
%151=PRODUCT_DEFINITION_FORMATION('','',%150);
%152=PRODUCT_DEFINITION('design','',%151,%45);
%154=PRODUCT_DEFINITION_SHAPE('','',%152);
%155=SHAPE_DEFINITION_REPRESENTATION(%154,%156);
%156=SHAPE_REPRESENTATION('assembly',(%13,%160),%5);
%160=AXIS2_PLACEMENT_3D('',%161,%11,%162);
%161=CARTESIAN_POINT('',(100.,0.,0.));
%162=DIRECTION('',(0.,1.,0.));
%170=NEXT_ASSEMBLY_USAGE_OCCURRENCE('NAUO4','rotated','',%152,%44,$);
%171=PRODUCT_DEFINITION_SHAPE('','',%170);
%172=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(%173,%171);
%173=(REPRESENTATION_RELATIONSHIP('','',%156,%48) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(%174) SHAPE_REPRESENTATION_RELATIONSHIP());
%174=ITEM_DEFINED_TRANSFORMATION('','',%160,%13);
%180=NEXT_ASSEMBLY_USAGE_OCCURRENCE('NAUO5','mirrored','',%152,%44,$);
%181=PRODUCT_DEFINITION_SHAPE('','',%180);
%182=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(%183,%181);
%183=(REPRESENTATION_RELATIONSHIP('','',%48,%156) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(%184) SHAPE_REPRESENTATION_RELATIONSHIP());
%184=CARTESIAN_TRANSFORMATION_OPERATOR_3D('',%12,%185,%10,1.,%11);
%185=DIRECTION('',(0.,-1.,0.));
";

#[test]
fn a_placement_written_from_the_assembly_side_is_inverted_and_a_mirror_is_skipped() {
    let (shapes, report) =
        read_shells(&step(&(PART.to_string() + ROTATED)), "rotated.step").unwrap();
    assert_eq!(report.skipped_occurrences, 1);
    let [shell] = placed(&shapes).try_into().ok().unwrap();
    // 部品の (10, 0, 0) は、z のまわりに 90 度回して x に 100 動かした (100, 10, 0)
    let moved = shell
        .placement
        .apply_point(geo_algorithms::Point3D::new(10.0, 0.0, 0.0));
    assert!(moved.distance_to(geo_algorithms::Point3D::new(100.0, 10.0, 0.0)) < 1.0e-9);
}

/// 部品（%44）を、軸が X で基準の方向のない配置（%190）に置くアセンブリ（%202）と、鏡映の出現でだけ部品を使う
/// アセンブリ（%212）
const AXIS_X: &str = "
%190=AXIS2_PLACEMENT_3D('',%10,%12,$);
%200=PRODUCT('A3','axis assembly','',(%41));
%201=PRODUCT_DEFINITION_FORMATION('','',%200);
%202=PRODUCT_DEFINITION('design','',%201,%45);
%204=PRODUCT_DEFINITION_SHAPE('','',%202);
%205=SHAPE_DEFINITION_REPRESENTATION(%204,%206);
%206=SHAPE_REPRESENTATION('assembly',(%13,%190),%5);
%207=NEXT_ASSEMBLY_USAGE_OCCURRENCE('NAUO6','axis x','',%202,%44,$);
%208=PRODUCT_DEFINITION_SHAPE('','',%207);
%209=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(%210,%208);
%210=(REPRESENTATION_RELATIONSHIP('','',%48,%206) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(%211) SHAPE_REPRESENTATION_RELATIONSHIP());
%211=ITEM_DEFINED_TRANSFORMATION('','',%13,%190);
";

#[test]
fn a_placement_along_x_without_a_reference_direction_follows_iso() {
    // 軸が X で基準の方向がなければ、X 軸の向きは Y（ISO 10303-42）。部品の (10, 0, 0) は (0, 10, 0)、(0, 0, 10) は
    // (10, 0, 0) に置く
    let (shapes, _) = read_shells(&step(&(PART.to_string() + AXIS_X)), "axis.step").unwrap();
    let [shell] = placed(&shapes).try_into().ok().unwrap();
    let place = |x: f64, y: f64, z: f64| {
        shell
            .placement
            .apply_point(geo_algorithms::Point3D::new(x, y, z))
    };
    assert!(
        place(10.0, 0.0, 0.0).distance_to(geo_algorithms::Point3D::new(0.0, 10.0, 0.0)) < 1.0e-9
    );
    assert!(
        place(0.0, 0.0, 10.0).distance_to(geo_algorithms::Point3D::new(10.0, 0.0, 0.0)) < 1.0e-9
    );
}

#[test]
fn a_part_used_only_by_a_skipped_occurrence_is_not_read_in_place() {
    // 鏡映の出現（NAUO5）だけで部品を使うアセンブリ。部品を配置なしで読み直さない
    let mirrored_only: String = ROTATED
        .lines()
        .filter(|line| !line.starts_with("%17"))
        .collect::<Vec<_>>()
        .join("\n");
    let data = PART.to_string() + &mirrored_only;
    assert_eq!(
        read_shells(&step(&data), "mirrored.step").err(),
        Some(StepImportError::NoShapes)
    );
}

/// 文脈の許容誤差を `uncertainty`（`None` なら書かない）にした部品を、モデルの許容誤差 `model` で読む（読めた
/// シェルと、読み込みの結果）
fn read_part_with_tolerances(
    uncertainty: Option<&str>,
    model: f64,
) -> (ImportedShapes, StepImportReport) {
    let data = match uncertainty {
        Some(value) => PART.replace(
            "LENGTH_MEASURE(1.E-07)",
            &format!("LENGTH_MEASURE({value})"),
        ),
        None => PART.replace(" GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((%4))", ""),
    };
    read_step(
        &step(&data),
        "part.step",
        ModelTolerance::new(model).unwrap(),
        &mut |_| ControlFlow::Continue(()),
    )
    .unwrap_or_else(|_| panic!("the part is read"))
}

/// シェル `shell` の面が使う頂点と稜線の許容誤差の、最小と最大
fn element_tolerance_range(shell: &ImportedShell) -> (f64, f64) {
    let brep = &shell.brep;
    let mut values = Vec::new();
    for face in brep.face_indices() {
        for &loop_index in brep.face(face).loops() {
            for edge_use in brep.face_loop(loop_index).uses() {
                let edge = brep.edge(edge_use.edge);
                values.push(edge.tolerance());
                values.push(brep.vertex(edge.start()).tolerance());
                values.push(brep.vertex(edge.end()).tolerance());
            }
        }
    }
    values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), &value| {
            (low.min(value), high.max(value))
        })
}

#[test]
fn elements_are_read_with_the_model_tolerance_as_their_floor() {
    // ファイルの値（1e-7）がモデルの許容誤差より小さければ、要素はモデルの許容誤差から始まり、警告しない
    let (shells, report) = read_part_with_tolerances(Some("1.E-07"), 0.001);
    assert_eq!(element_tolerance_range(&shells.shells[0]).0, 0.001);
    assert_eq!(report.coarse_tolerance, None);
    // ファイルに値がなければ、要素はモデルの許容誤差から始まり、警告しない
    let (shells, report) = read_part_with_tolerances(None, 0.001);
    assert_eq!(element_tolerance_range(&shells.shells[0]).0, 0.001);
    assert_eq!(report.coarse_tolerance, None);
}

#[test]
fn a_file_tolerance_coarser_than_the_model_is_used_and_warned() {
    let (shells, report) = read_part_with_tolerances(Some("0.01"), 0.001);
    assert_eq!(element_tolerance_range(&shells.shells[0]).0, 0.01);
    assert_eq!(
        report.coarse_tolerance,
        Some(CoarseTolerance {
            file: 0.01,
            model: 0.001
        })
    );
}

#[test]
fn a_tiny_solid_is_limited_to_the_model_tolerance() {
    // 立体の大きさ（約 35 mm）の 1e-3 倍はモデルの許容誤差 0.1 より小さいので、上限はモデルの許容誤差になり、
    // ファイルの値 0.5 は、そこまでにする
    let (shells, report) = read_part_with_tolerances(Some("0.5"), 0.1);
    assert_eq!(element_tolerance_range(&shells.shells[0]), (0.1, 0.1));
    assert_eq!(
        report.coarse_tolerance,
        Some(CoarseTolerance {
            file: 0.5,
            model: 0.1
        })
    );
}

/// 読み込みの進み具合を集め、`stop_at` 回目の知らせで止めると返す閉包で読む（読めなかった理由と、知らせた進み具合を
/// 返す）
fn read_reporting(
    bytes: &[u8],
    stop_at: Option<usize>,
) -> (
    Option<TaskFailure<StepImportError>>,
    Vec<StepImportProgress>,
) {
    let mut reports = Vec::new();
    let result = read_step(
        bytes,
        "part.step",
        ModelTolerance::DEFAULT,
        &mut |progress| {
            reports.push(progress);
            if Some(reports.len()) == stop_at {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        },
    );
    (result.err(), reports)
}

#[test]
fn progress_is_reported_at_the_start_of_each_stage_in_order() {
    let (failure, reports) = read_reporting(&step(PART), None);

    assert_eq!(failure, None);
    // 小さなファイルは区切りに届かないので、段の初めと、B-rep を作る段の表現の要素ごとに知らせる
    let stages: Vec<StepImportStage> = reports.iter().map(|progress| progress.stage).collect();
    assert_eq!(
        stages,
        [
            StepImportStage::Syntax,
            StepImportStage::Records,
            StepImportStage::Geometry,
            StepImportStage::Topology,
            StepImportStage::Topology,
        ]
    );
    // 全体の量は変わらず、済んだ量は減らない。読む処理は、表示用の三角形の段の量を残して終わる
    assert!(
        reports
            .iter()
            .all(|progress| progress.total == PROGRESS_TOTAL)
    );
    assert!(reports.is_sorted_by_key(|progress| progress.done));
    assert_eq!(reports[0].done, 0);
    let (display_start, display_span) = StepImportStage::DisplayMeshes.span();
    assert!(reports.iter().all(|progress| progress.done < display_start));
    assert_eq!(display_start + display_span, PROGRESS_TOTAL);
}

#[test]
fn reading_stops_at_the_stage_where_the_progress_closure_breaks() {
    let bytes = step(PART);
    let (_, all) = read_reporting(&bytes, None);
    for stop_at in 1..=all.len() {
        let (failure, reports) = read_reporting(&bytes, Some(stop_at));

        assert_eq!(
            failure,
            Some(TaskFailure::Cancelled),
            "stopped at report {stop_at}"
        );
        // 止めると返した後は知らせず、止めるまでの知らせは、止めないときと同じ
        assert_eq!(reports, all[..stop_at]);
    }
}

#[test]
fn the_overall_progress_of_a_stage_stays_within_the_span_of_the_stage() {
    let (start, span) = StepImportStage::Topology.span();
    let at =
        |done, total| StepImportProgress::in_stage(StepImportStage::Topology, done, total).done;

    assert_eq!(at(0, 4), start);
    assert_eq!(at(2, 4), start + span / 2);
    assert_eq!(at(4, 4), start + span);
    // 全体の数が 0 のとき・済んだ数が全体の数を超えるときも、段の量の中に収める
    assert_eq!(at(0, 0), start);
    assert_eq!(at(9, 4), start + span);
}

#[test]
fn the_control_point_budget_includes_the_nurbs_extrusion_profile() {
    use crate::product_shape::test_fixtures::{extruded_arch_brep, extruded_ellipse_brep};

    // 3 制御点ずつの NURBS 稜線が 2 本、さらに押し出しの面の元の曲線に 3 点。
    assert_eq!(control_points(&extruded_arch_brep()), 9);
    // 解析的な楕円とその押し出しには、数える制御点がない。
    assert_eq!(control_points(&extruded_ellipse_brep()), 0);
}
