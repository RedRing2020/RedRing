# Geometric Tolerance Usage Rules

最終更新: 2026-11-30

## 目的

幾何演算におけるトレランスの責務を明確化し、正本と互換層の混在を段階的に解消するための運用ルールを定義する。

## 設計原則

- 正本は `geo_contracts::ToleranceSettings` とする。
- API入力トレランスは呼び出し元が `ToleranceSettings` から取得し、明示的に渡す。
- スケーリング責務は呼び出し元に置く。
- 互換層は暫定運用とし、新規実装での依存追加を禁止する。

## 許容誤差の種類と持ち主（#1465）

許容誤差を、意味と持ち主で 4 つに分ける。`ToleranceSettings` が受け持つのは、このうち 2 つめ（幾何の判定）だけで、この文書の後の節（判定種別ごとの選択ルール 〜 #671）は、その運用を決める。

| 種類 | 意味 | 持ち主 | アルゴリズムへの渡し方 |
|---|---|---|---|
| 計算の誤差・収束の閾値 | 丸め誤差の範囲・ゼロ判定・反復の収束 | `foundation/analysis`（`consts` の `numerical`・`precision`） | 固定の値。アプリの設定で変えない |
| 幾何の判定の許容誤差 | 距離・角度の一致・包含の判定 | `geo_core` の `ToleranceSettings`（`geo_contracts` が再エクスポートする） | 呼び出し元が選んで引数で渡す（この文書の後の節） |
| モデルの許容誤差 | これより細かい違いを区別しない、モデルの精度。B-rep の全体の許容誤差（頂点・稜線の許容誤差の下限） | `application` の空間モデル（.rrm に保存する。#1357） | `Brep` を作るときに渡し、`Brep` と要素（頂点・稜線）が持つ。下流のアルゴリズムは `Brep`・要素の許容誤差を読むか、引数で受ける |
| 用途の許容誤差 | 表示・三角形分割・読み込み・CAM が、それぞれの目的で守る値と、計算の上限 | 用途の持ち主ごと（表示は `viewmodel`、三角形分割・読み込みは `application`、CAM の工程の精度は工程） | 持ち主が、設定の型（`FaceTriangulationSettings`・`ImportToleranceSettings` など）か引数でアルゴリズムに渡す |

- `analysis`・`geo_*`・`cam_*` のアルゴリズムの層は、モデルの許容誤差と用途の許容誤差の既定値を持たない。値は呼び出し元が決めて渡す
- アルゴリズムの作りの中の値（三角形分割の法線の角の上限など、用途で変えず、利用者が選ぶものでもない値）は、許容誤差ではなく、そのアルゴリズムのクレートの定数とする
- 頂点・稜線の許容誤差は、要素ごとの予算として扱う（次の「頂点・稜線の許容誤差の予算」。トレラントなモデルとしての考え方の正本は、`TOPOLOGY_ENTITY_LAYER_DESIGN.md` の「誤差伝搬を抑えるための局所予算と共有予算の分離」）

### 計算の誤差（`analysis`）

`foundation/analysis` は純粋な数学の計算のクレートとし、`consts` には計算の誤差と収束の閾値（と数学の定数・試験の許容誤差）だけを置く。CAD・CAM の意味を持つ値（`tessellation`・`import_tolerance`）と、使われていない `game` は、次の表の所に移して消す。

| 今の値 | 値 | 移し先 | 理由 |
|---|---|---|---|
| `tessellation::MAX_CHORD_ANGLE_DEGREES` | 20 度 | `application`（三角形分割・曲線の分け方の角度の上限） | 小さな円が多角形に見えすぎないようにする、見た目と加工のための値 |
| `tessellation::MAX_TRIANGLE_NORMAL_ANGLE_DEGREES` | 60 度 | `geo_algorithms` の三角形分割の中の定数 | 極の近くの (u, v) のゆがみから決めた、分け方の作りの値（`TRIMMED_FACE_TESSELLATION_DESIGN.md` 6.2） |
| `tessellation::GRID_DIAGONAL_TO_STEP_RATIO` | 0.95 | `geo_algorithms` の三角形分割の中の定数 | 初めの格子と細分化の釣り合いを決める、分け方の作りの値（同 6.3） |
| `tessellation::POLE_PARAMETER_TOLERANCE` | 1e-9 | `analysis` の `numerical` | パラメータの値の比較の丸めの閾値（計算の誤差）。`geo_topology`・`geo_algorithms` の両方が使う |
| `import_tolerance::ELEMENT_TOLERANCE_LIMIT_RATIO` | 1e-3 | `application`（読み込みの設定） | 読み込みの設定（`BREP_AND_STEP_IMPORT_DESIGN.md` 6.1） |
| `import_tolerance::DEVIATION_FACTOR` | 1.5 | `application`（読み込みの設定）。値は 2 に変える（次の「頂点・稜線の許容誤差の予算」） | 同上 |
| `game` の f32 の数学の定数（π・角度など） | — | 消す | 使われていない。要るときは標準ライブラリの定数を使う |
| `game` の f32 の幾何の許容誤差 3 つ | 1e-6 | `analysis` の `precision` に `_F32` の名前で移す | f32 の丸め誤差の範囲（計算の誤差）。`GeometricTolerance` の f32 の実装が使う |

移す順は次のとおりとし、それぞれ子の Issue で行う。

1. `game` を消す（ほかと独立。外から使われていない）
2. 用途の許容誤差の既定値を持ち主に移し、`tessellation`・`import_tolerance` を上の表の所に移して消す（値は変えない）
3. モデルの許容誤差を空間モデルに持ち、.rrm に保存する（#1357。既定値は次の節）
4. 読み込みで頂点・稜線の許容誤差を広げる倍率を 1.5 から 2 にする（2 の後。大きな STEP で、上限に届く要素の数を計測する）
5. 三角形分割で、境界から来た離れを境界の側の扱いとして受け入れ、今の幅の下限を置き換える。CAM の入力で、境界のそばは境界の離れの上限までしか担保しないことを警告にする（4 の後。判定と値は計測して決める）
6. STEP をモデルの許容誤差で読み込み、STEP の宣言した許容誤差がモデルの許容誤差より大きいときに、読み込みの結果で警告する（3 の後。#1515）

### モデルの許容誤差

- 空間モデルが 1 つ持ち、.rrm に保存する（#1357、`BREP_AND_STEP_IMPORT_DESIGN.md` 6.1）。モデルで作る `Brep` も、読み込んだ `Brep` も、モデルの許容誤差を `Brep` の全体の許容誤差にする
- 新しいモデルを作るときの既定値は **0.001 mm** とし、`application` が持つ。利用者は作るときだけ変えられる
- 形状を持つモデルでは、モデルの許容誤差を変えない（変えると、作った表の確かめが成り立たなくなるため）。形状を持たないモデルでは、STEP の読み込みで決め直せる（#1542。次の「STEP の宣言した許容誤差とモデルの許容誤差」）
  - 機械の CAD でよく使う精度で、CAM の工程の精度（`press_rough`）と同じ
  - `ToleranceSettings::standard()` の距離の許容誤差（1e-6 mm）は、計算の誤差に近い幾何の判定の既定で、モデルの精度ではない。モデルの許容誤差の既定値に使わない
- 既定値を 0.001 mm にしても、STEP は開いているモデルに加える読み込みで、ファイルの宣言する値も 0.001〜0.0254 mm やもっと細かい値までまちまちなので、モデルとの差は、ふつうに起きる穏やかな差として残る。1e-6 を直すことと、モデル・稜線の許容誤差を三角形分割や CAM に渡すことは、両方とも要る
- 前の版の .rrm（モデルの許容誤差を持たない。中の `Brep` の全体の許容誤差は 1e-6 mm）は、モデルの許容誤差を既定値（0.001 mm）として開く（#1357）。中の `Brep` は、保存した全体の許容誤差（1e-6 mm）のまま持ち、作り直さない。開いた後でモデルで作る `Brep` と読み込む `Brep` は、モデルの許容誤差を使う。保存すると、既定値を書く
- 実装: `application` の `ModelTolerance`（既定値 `ModelTolerance::DEFAULT`）。空間モデル（`SpaceModel`）を作るときに渡し、.rrm の区画 `INFO` に保存する（`SPACE_MODEL_FILE_DESIGN.md` 4.1）。新しいモデルを作るときに値を入れる画面は、まだ作らない（新規は既定値で作る）

### STEP の宣言した許容誤差とモデルの許容誤差

STEP は、開いているモデルに加える（モデルの許容誤差は、読み込む前に決まっている）。形状を持つモデルでは、STEP の表現の文脈の許容誤差（`UNCERTAINTY_MEASURE_WITH_UNIT`）は、モデルの許容誤差を変えず、要素（頂点・稜線）の許容誤差の初めの値にだけ使う（`BREP_AND_STEP_IMPORT_DESIGN.md` 6.1）。形状を持たないモデルでは、下の「形状を持たないモデルへの読み込み」のとおり、モデルの許容誤差を STEP の値に合わせられる。

| 場合 | 要素の初めの値 | 読み込みの結果 |
|---|---|---|
| STEP の値 ≤ モデルの許容誤差 | モデルの許容誤差 | そのまま |
| STEP の値 > モデルの許容誤差 | STEP の値（上限まで） | 警告する（データの精度がモデルより粗い。ファイルの値とモデルの値を書く） |
| STEP に値がない | モデルの許容誤差 | そのまま |

- 警告は、読み込みは成り立つが、そのデータでは、モデルの許容誤差まで区別できないことを知らせる
- 読み込みを断らないのは、多くの STEP（0.001〜0.01 mm を宣言する）が、細かいモデルに入れられなくなるため
- 要素の許容誤差の上限（立体の大きさ × 比）がモデルの許容誤差より小さい（とても小さな立体）ときは、モデルの許容誤差を上限にする（要素の許容誤差を、モデルの許容誤差より小さくしないため）

#### 形状を持たないモデルへの読み込み（#1542）

新しく作ったままのモデル・STEP から作る新しいモデル（新規読み込み）・形状のないモデルファイルを開いたモデルなど、形状を持たないモデルに読むときは、STEP の値がモデルの許容誤差より大きければ、モデルの許容誤差を STEP の値に決め直せる。空のモデルに初めて読むときに、警告の後でモデルの許容誤差を直す手段がないため。

- 決め方は、アプリの設定で選ぶ。聞かずに合わせる（既定）か、読み込みの途中で合わせるかを聞くか。聞くときに合わせないと答えたら、今の値のまま読み、上の表のとおり警告する
- STEP の値が、モデルの許容誤差以下・値がないときは、聞かずに今の値で読む（小さい値に合わせると、要素の許容誤差を広げることが増えるだけで、利点がないため）
- STEP の値は、立体・シェルを載せた表現の文脈の許容誤差の最大とする。B-rep を作る前（中間データの後）に求めるので、作れなかった立体の文脈も含む（警告の判定は、作れた立体・シェルの文脈だけを見る）
- 合わせたときは、その値で B-rep を作るので、警告は出ない。読み込みの知らせに、合わせた値を書く
- 聞くときは、B-rep を作る前で読み込みを止め、答えを受けてから、読んだ中身でそのまま続ける（STEP を 2 度読まない）。取り消すと、何も加えない
- モデルの許容誤差を変えるのは、形状を加えられたときだけとする（加えられなければ、前の値のまま）
- 「まだ決まっていない」は、形状の有無だけで見分け、利用者が値を選んだかの状態は持たない（値を選ぶ画面がないため）
- 実装: `application` の `read_step_contents`（中間データ・曲線と曲面まで読み、`StepFileContents::file_tolerance` で STEP の値を返す）と `build_step_shapes`（決めた値で B-rep を作る）、`SpaceModel::add_step_shapes`（形状を持たないモデルでは、モデルの許容誤差を、形状を作ったときの値にする）。`viewmodel` の `StepReading` が、決め方（`StepToleranceMatching`）に従って値を決め、聞くときは止めて `StepReadingOutcome::Asking` を返す

### 頂点・稜線の許容誤差の予算

頂点・稜線の許容誤差は、その要素が使ってよい離れの予算とする（`TOPOLOGY_ENTITY_LAYER_DESIGN.md` の「誤差伝搬を抑えるための局所予算と共有予算の分離」を正本とする）。1 つの許容誤差を、つながる要素のそれぞれに使い回さない。

- **稜線**: 稜線の許容誤差 τ を予算とし、稜線（3 次元の曲線）と、稜線を使う各々の面の曲面の離れを τ/2 以内に保つ。2 つの面の曲面どうしの離れは、稜線の上で τ に収まる
  - τ/2 に収めるのは、ずれを測る点（`BREP_AND_STEP_IMPORT_DESIGN.md` 6.1・5.5.1 の点）での離れとする。測る点の間では、5.5.1 と同じく、わずかに超えることがある（点の間の最大を上から抑える方法は、要ると分かったときに決める）
  - 読み込みで広げるときは、測ったずれの 2 倍にする（前は 1.5 倍で、ずれが τ/2 を超えていた）。倍率は 2 以上でなければならない（2 より小さいと、ずれが τ/2 を超える）。利用者が変えた値も、2 より小さければ受け付けない。広げる上限（立体の大きさ × 1e-3）はそのまま
  - 基準は、モデルの許容誤差ではなく稜線ごとの τ とする（ずれに合わせて稜線ごとに広げる仕組みは残す）
- **頂点**: 同じ考え方で、頂点の点と、頂点を使う稜線の曲線の離れを、頂点の許容誤差の半分以内にする（広げるときはずれの 2 倍）。頂点の許容誤差を、使う稜線の許容誤差以上にそろえる決まりは残す
  - まとめた頂点（`BREP_AND_STEP_IMPORT_DESIGN.md` 6.2）にも当てる。まとめた後の点と、まとめた頂点を使う各々の稜線の離れが、まとめた後の許容誤差の半分以内になるよう、許容誤差を広げる（離れの 2 倍以上にする）。広げた値が上限を超えるときは、まとめない（6.2 の今の決まり）
- **境界の離れの上限**: 三角形分割の境界（シェルにした頂点と稜線の点、とその間の弦）の、面の曲面からの離れの上限は、次の和とする。CAM の入力で知らせる値も、これにする
  - どの項も、離れを測る点での値とする（稜線と面の離れは 6.1・5.5.1 の点、NURBS 曲線の弦と曲線の離れは `TRIMMED_FACE_TESSELLATION_DESIGN.md` 5.1 の 7 点）。測る点の間では、わずかに超えることがある。この上限は、点の間まで含めた最大を保証する値ではなく、測る点での目安とし、CAM の警告もそう知らせる（点の間の最大を上から抑える方法は、要ると分かったときに決める）
  - 稜線の点: 稜線の許容誤差 τ_e の半分
  - 頂点の点: 頂点の許容誤差 τ_v の半分と τ_e の半分の和（頂点は稜線から τ_v/2、稜線は面から τ_e/2 外れうる。三角形分割は頂点の点を使う。`TRIMMED_FACE_TESSELLATION_DESIGN.md` 5 章）
  - 境界の辺の弦: 両端の点の離れに、稜線を分けた許容弦誤差を足した値（境界の弦は、曲線から許容弦誤差まで外れる。同 5.1）
- 倍率を 2 にした時点（移す順の 4）の全体の許容誤差は 1e-6 mm だったので、それまでの読み込みの結果との互換は重視しない（全体の許容誤差は、移す順の 6 でモデルの許容誤差にした）。倍率を 2 にしても上限に届く稜線はまれと見ており、大きな STEP で計測して確かめる（移す順の 4）

### 用途の許容誤差

用途の許容誤差は、用途の持ち主ごとに置き、アルゴリズムには引数で渡す。

| 値 | 持ち主 | 今の置き場 | 既定 | 渡す先 |
|---|---|---|---|---|
| 面の表示の許容誤差 | `viewmodel` の表示の設定 | `viewmodel` の `ProductShapeDisplaySettings::chord_tolerance`（設定の画面で変え、アプリの設定のファイルに残す。選べる範囲 0.005〜1 mm は `view` のアプリの設定の定数。#1437） | 0.05 mm | B-rep の三角形分割（表示の三角形） |
| 稜線の表示の許容誤差 | `viewmodel` の表示の設定 | `viewmodel` の `ProductShapeDisplaySettings::edge_chord_tolerance`（同上。範囲 0.001〜1 mm。#1534） | 0.01 mm | B-rep の稜線の線（表示） |
| 曲線の分け方・三角形分割の角度の上限 | `application` | `application` の `shell_mesh` の定数（#1513 で `analysis` の `tessellation` から移した） | 20 度 | `FaceTriangulationSettings::max_angle`・曲線を点に分ける設定 |
| 1 つの面の頂点の数の上限・繰り返しの回数の上限 | `application` | `application` の `shell_mesh` の定数（このまま） | 200 万・64 回 | `FaceTriangulationSettings` |
| 読み込みの要素の許容誤差の上限の比・ずれに掛ける倍率 | `application` | `application` の `step_import` の定数（#1513 で `analysis` の `import_tolerance` から移した） | 1e-3・1.5（移す順の 4 で 2） | `geo_step` の `ImportToleranceSettings` |
| ツールパスの円弧を線分に分ける弦誤差 | `application` | `application` の `cam_simulation_workflow` の定数（#1519 で `geo_algorithms` から移した。切削シミュレーションの入力で渡す。下限 0.001 mm は `cam_sim` の定数。#1538） | 0.1 mm | 切削の再生・シミュレーションの線分 |
| CAM の工程の精度 | 工程（`cam_core` の精度プロファイル `ToleranceProfile`） | 同（このまま） | `press_rough` 0.001 mm・`mold_finish` 0.0001 mm | ツールパスの生成の入力の三角形の許容弦誤差 |

- 三角形の幅の下限（前は `application` の `shell_mesh` の `MIN_WIDTH_TO_EDGE_TOLERANCE_RATIO`。稜線の許容誤差の 2 倍）は、用途の許容誤差として残さず、境界から来た離れの扱いに置き換えた（次の節。移す順の 5。#1514）
- CAM の工程の精度は、工程ごとの値（.rrm に保存する工程の内容）で、`application` が工程から読んで渡す
- 利用者が変えられるようにする値は、アプリの設定（`settings.json`）に保存する。.rrm には入れない（モデルのデータではなく、使う人・画面・機械の設定のため）。モデルが違っても同じ値を使う
- `geo_step` の `ImportToleranceSettings` と `geo_algorithms` の設定の型は、既定値（`Default`）を持たない。試験は、試験の中で値を決める
  - 前にあった既定値（`ImportToleranceSettings` の `Default`、`geo_algorithms` の `DEFAULT_CIRCULAR_ARC_CHORD_TOLERANCE_MM` と、それを使う `CircularArcPolylineOptions` の `Default`・`simulation_default`）は消した。円弧の弦誤差は、ジョブのランナー（別のプロセス）で動く切削シミュレーションも使うので、`application` が持ち、切削シミュレーションの入力（`RRSI`）で渡す（#1519）。切削の再生は、取り込んだ結果の入力の値で分ける（切削シミュレーションと同じ線分にするため）。表示のツールパスの円弧の分け方は、`viewmodel` の表示の設定が自分の既定値を持つ
  - 円弧の弦誤差の下限は 0.001 mm とし、`cam_sim` の定数（`MIN_ARC_CHORD_TOLERANCE`）に置く（#1538）。切削シミュレーションの入力の契約で、Preflight と再生を開くときの両方で、円弧を分ける前に断る（有限でない値・下限より小さい値）
    - 根拠: 新しいモデルの許容誤差の既定値と、CAM の工程の精度 `press_rough` と同じ値で、これより細かい違いをモデルは区別しない。1 つの円弧の分割の数は、およそ 中心角 × √(半径 / (8 × 弦誤差)) で、0.001 mm では半径 100 mm の全円で約 700、半径 1000 mm でも約 2,200 に収まる（下限がないと、`f64::EPSILON` を少し超える値で半径 1.5 mm の半円が約 1 億に分かれる。`f64::EPSILON` 以下では許容誤差を守らない 4 分割になる）
    - `mold_finish`（0.0001 mm）の工程でも、切削シミュレーションの線分は 0.001 mm より細かくしない。使う人が弦誤差を変えられるようにするときは、設定を読むときに下限を確かめ、満たさない値は既定値に戻して知らせる（設定の値で起動や計算が止まらないようにする）

### 用途の許容誤差がモデル・稜線の許容誤差より細かいとき

用途の許容誤差が、稜線の予算 τ/2 より細かいとき（CAM の工程の精度 0.001 mm と、τ = 0.01 mm の稜線など）も、処理を続け、守れない所を知らせる。用途の許容誤差を、黙ってモデル・稜線の許容誤差まで粗くはしない（利用者が選んだ値は、守れる所では守る）。

- **三角形分割**: シェルにした（頂点と稜線をまとめた）境界の点を正として、三角形に分ける。隣の面と同じ点を使うので、隙間はできない（`TRIMMED_FACE_TESSELLATION_DESIGN.md` 5 章）
  - 境界は、稜線と頂点の予算の中で、その面の曲面から境界の離れの上限（前の節）まで離れうる。境界のそばの三角形の曲面からの離れが、境界そのものの離れから来ているなら、境界の側の扱いとして受け入れ、点を足して直さない
  - 境界のそばの内側の点は、境界の離れを内側へなめらかに広げた形の上に置き、三角形はその形に許容弦誤差で沿わせる（#1529。稜線と面の離れの予算 τ/2 は、多面体で近似したときの離れも許すためでもあり、境界のそばの形を稜線の側へ寄せるのは、その予算の中にある）。境界から来た離れの判定と印は、元の曲面からの離れで見る
  - どの三角形を境界から来た離れとみなすかの判定は、`TRIMMED_FACE_TESSELLATION_DESIGN.md` 6.2 に書いた（#1514。境界の点を角に持つ三角形は、角の境界の点の離れに許容弦誤差を足した値まで許す。#1524。足す点も重心も境界の辺のそばの帯に入る三角形は、その帯の幅（許容弦誤差に、境界の辺と境界の点の離れを足した値）まで許す）。前の「稜線の許容誤差の 2 倍の幅の下限」（#1469）は、この決まりに置き換えた。稜線の許容誤差の 2 倍の離れを許すのは、稜線の予算（τ/2）の 4 倍で、危ないため
  - シェルにする前と後で、同じ面の三角形の形が違ってよい（境界の点が変わるため）
  - 境界から来た離れを受け入れた三角形があったかを、面ごとに返す
- **表示**: 境界から来た離れを受け入れた面も、細分化の上限で終えた面も、そのまま出す（#1489。表示の許容弦誤差は見た目の目安）
- **CAM の入力**: 工程の精度が τ/2 より細かくても、加工は続ける。境界のそばは境界の離れの上限（稜線の点で τ_e/2、頂点の点で (τ_v + τ_e)/2、境界の弦はそれに許容弦誤差を足した値。どれも測る点での目安）までしか担保しないことを、工程の結果に、面ごとの警告で出す。細分化の上限で終えた面は、今までどおり誤り（面を三角形にできない）とする（どこが許容弦誤差を超えたかが分からず、削り込みになりうるため）

## 現状の責務構造

### 正本（維持）

- `model/geo_contracts/src/tolerance.rs`
- 提供: `ToleranceSettings<T>`
- 役割: 幾何演算で使用する標準トレランスの単一の情報源

### 派生利用（維持）

- `model/geo_algorithms/src/octree/tolerance.rs`
- 提供: `OctreeTolerance<T>`
- 役割: `ToleranceSettings::relaxed().distance_tolerance` から Octree 用閾値を派生
- 方針: 幾何判定の別正本を作らず、用途特化の派生のみ許可

### 廃止済み互換層（履歴）

- `model/geo_contracts/src/tolerance_migration.rs`
- 提供: `DefaultTolerances`, `ScalarToleranceExt`
- 状態: 廃止済み

- `model/geo_algorithms/src/tolerance.rs`
- 提供: `ToleranceContext`
- 状態: 廃止済み（Issue #377）

## 判定種別ごとの選択ルール

| 判定種別 | 既定参照元 | 運用ルール |
| --- | --- | --- |
| 距離しきい値（包含、近接、一致） | `ToleranceSettings::distance_tolerance` | 呼び出し境界で受け渡した値を優先する |
| 中心点・近傍判定（magnitude / distance 比較） | `default_distance_tolerance` | 関数名に「angle」を含む場合でも、magnitude/distance と比較するなら距離トレランスを使う |
| 角度しきい値（平行、垂直、角度比較） | `ToleranceSettings::angle_tolerance` | API呼び出し側でプロファイルを選択して渡す |
| 外積誤差（平行判定補助） | `default_parallel_cross_error_tolerance<T>()` | 型依存閾値を使用し、関数内マジックナンバーを追加しない |
| 内積誤差（直交判定補助） | `default_orthogonality_dot_error_tolerance<T>()` | 型依存閾値を使用し、用途を直交判定に限定する |
| 数値解法の収束補助 | `foundation/analysis/src/consts.rs` | 幾何意味判定の正本としては使わない |

## 判定式の次元整合ルール

トレランスの選択は、関数名ではなく「最終比較している量の次元」で決定する。

1. 最終比較量が距離（length）なら距離トレランスを使う。
2. 最終比較量が角度（radian）なら角度トレランスを使う。
3. 最終比較量が無次元量（正規化済み内積/外積誤差）なら無次元しきい値を使う。

補足:

- 途中計算に角度や外積が現れても、最終的に距離へ変換して比較する場合は距離トレランスを採用する。
- 関数名に `angle` を含んでも、実際の比較対象が `magnitude` / `distance` なら距離トレランスを使う。

## 幾何判定における正規化ルール

スカラ三重積のような「距離以外の量」を距離トレランスと比較する場合は、意味量（距離）へ正規化してから比較する。

1. 交差/ねじれ判定で三重積を使う場合、`|triple| / |cross|` で直線間最短距離へ変換して比較する。
2. `|triple| <= tolerance` のような未正規化比較を、距離トレランス判定の正本にしない。
3. 正規化で分母ゼロ近傍になる場合は、先に平行判定（またはゼロ近傍ガード）を実施する。

## `geo_algorithms` unit tests のトレランス運用補足

`geo_algorithms` の unit テストで新規ケースを追加する場合は、既存慣例に合わせて標準トレランス関数を優先する。

1. `let tolerance = 1e-9;` の直接記述を常用しない。
2. 既存ファイルに `standard_distance_tol()` 等の標準関数がある場合はそれを使う。
3. 標準値より緩い/厳しい値が必要な場合は、理由をテスト内コメントで明示する。

## `default_*` と `Scalar` 関連定数の境界

Issue #548 では、`default_parallel_cross_error_tolerance<T>()` /
`default_orthogonality_dot_error_tolerance<T>()` と、`Scalar` の関連定数
`T::PARALLEL_CROSS_ERROR_TOLERANCE` /
`T::ORTHOGONALITY_DOT_ERROR_TOLERANCE` の責務境界を次で固定する。

- 数値定数の保持層は `foundation/analysis` とする
- geo 系の公開参照面は `geo_contracts` の `default_*` を正本とする
- `Scalar` 関連定数は公開方針の正本ではなく、`default_*` を支える橋渡しと低レベル kernel 向けの内部表現とみなす
- したがって、geo 実装層で「どの値を既定とするか」を決めるときは `default_*` を使い、`T::*` 直接参照を公開面の判断点にしない

この整理により、`analysis` は純粋な数値定数の保持に閉じ、`geo_contracts` は geo 系 API の公開入口として振る舞う。

### レイヤー別の直接参照ルール

| レイヤー | `default_*` | `T::*` 直接参照 | 位置づけ |
| --- | --- | --- | --- |
| `foundation/analysis` | 不要 | 定義元として保持 | 数値定数の正本 |
| `geo_contracts` | 公開する | ラッパー実装でのみ許可 | 公開境界 |
| `geo_core` / `geo_commons` | 任意 | 低レベル kernel に限定して許可 | 数値演算の内部実装 |
| `geo_primitives` / `geo_nurbs` | 原則こちらを使う | 公開 operations では禁止 | shape 実装入口 |
| `geo_algorithms` | 明示入力か `default_*` | 原則禁止 | 高レベル API |
| tests | テスト対象の公開面に合わせる | 低レベル kernel テストに限定 | 振る舞い検証 |

補足:

- `geo_core::Vector2D` / `Vector3D` のような基礎ベクトル演算は、低レベル kernel として `T::*` を内部で読んでよい
- `geo_primitives` の relation / intersection / validation 系 API は、公開面の既定値選択として `default_*` を使う
- 単に値が同じであることを理由に `geo_primitives` で `T::*` を読み続ける運用は採らない

### #548 時点の移行単位

`#548` 自体は設計固定 Issue とし、実装置換は後続 Phase に分ける。分割単位は次を基本とする。

1. 文書正規化: `default_*` と `T::*` の責務境界を固定する
2. `geo_primitives` / `geo_nurbs` の公開 operations から `T::*` 直接参照を除去する
3. `geo_algorithms` の relation / intersection / validation 経路を同ルールへ揃える
4. `geo_core` / `geo_commons` に残す `T::*` 直接参照が低レベル kernel に閉じているかを再点検する

この時点では `Scalar` の関連定数を即座に非公開化しない。まず利用境界を固定し、`default_*` への移行が収束した後に、非公開化の可否を再評価する。

## `geo_algorithms` の tolerance 入口ルール

Issue #611 では、`geo_algorithms` の tolerance 入口を「明示入力中心」で固定する。

前提認識は次の通り。

- `geo_algorithms` の collision / intersection / distance 系 API は、すでに free function + 明示 `tolerance` 引数を中心に構成されている
- `geo_algorithms` は `geo_primitives` と違い、`T::ORTHOGONALITY_DOT_ERROR_TOLERANCE` / `T::PARALLEL_CROSS_ERROR_TOLERANCE` の直接参照を主問題として持っていない
- `ToleranceSettings` の利用は主に tests や `OctreeTolerance` のような用途特化派生に留まっている

したがって、`geo_algorithms` で先に固定すべきなのは「どの値を使うか」より「どこで値を選ぶか」である。

### 基本方針

- `geo_algorithms` の正本 API は明示 `tolerance` 引数を受け取る形を維持する
- `ToleranceSettings` からの標準値選択は呼び出し境界で行う
- `geo_algorithms` 本体に暗黙既定値をばらまかない
- 用途特化の派生設定は許可するが、別正本を作らない

### モジュール別の運用ルール

| モジュール | 入口ルール | 備考 |
| --- | --- | --- |
| `collision` | 明示 `tolerance` 入力を正本とする | 形状ペア free function は既存方針を維持 |
| `intersection` | 明示 `tolerance` 入力を正本とする | `IntersectionResult` へ渡す `tolerance_used` も入力値を使う |
| `distance` | 既定値を持ち込まない | 距離計算自体は純関数として扱い、必要なら呼び出し側で比較閾値を選ぶ |
| `octree` | `ToleranceSettings` からの用途特化派生を許可する | `OctreeTolerance` は用途特化 wrapper として維持 |
| tests/examples | `ToleranceSettings` を利用してよい | 公開 API の正本ではなく呼び出し例として扱う |

### convenience 入口の扱い

現段階では、`geo_algorithms` 本体へ `ToleranceSettings` ベースの convenience 入口を追加しない。

理由は次の通り。

- 既存 API は明示入力で一貫しており、責務境界が崩れていない
- convenience 入口を早期導入すると、呼び出し境界と `geo_algorithms` 本体の責務が再び混ざりやすい
- 必要性が実利用で確認された後でも、本体 API を変えず薄い wrapper として追加できる

したがって、将来 convenience 入口が必要になった場合でも、次を条件とする。

- 本体 API は明示入力のまま維持する
- wrapper は `ToleranceSettings` から必要値を取り出して委譲するだけに留める
- collision / intersection / distance のすべてへ一律導入せず、利用頻度の高い入口から限定導入を検討する

### 実装への含意

- `geo_algorithms` で新規 API を追加する場合、まず明示 `tolerance` 引数版を定義する
- `ToleranceSettings` を直接受ける API を追加する場合は、正本 API ではなく wrapper か用途特化設定であることを明示する
- tests や examples では `ToleranceSettings::<T>::standard()` / `relaxed()` を使ってよいが、その運用を本体 API の既定値へ逆流させない

### tests における使い分け

`geo_algorithms` の tests では、unit テストと integration テストで tolerance の扱いを分ける。

- unit テスト: 原則 `analysis::test_constants` か意味付きローカル定数を使う
- integration テスト: `ToleranceSettings` を使ってよい
- examples / docs 相当の確認も `ToleranceSettings` を使ってよい

unit テストで `ToleranceSettings` を常用しない理由は次の通り。

- 失敗理由が「アルゴリズムの退行」か「標準プロファイル値の変更」かを切り分けやすくするため
- 本体 API が明示 `tolerance` 入力を正本とする方針と整合させるため

integration テストで `ToleranceSettings` を使ってよい理由は次の通り。

- 呼び出し境界で `ToleranceSettings` から値を選んで渡す実利用経路の確認になるため
- tests 側で `ToleranceSettings` 利用を完全に排除すると、公開入口との接続回帰を拾いにくくなるため

したがって、`ToleranceSettings` を使う tests は「公開入口との接続確認」であることを意図として持ち、アルゴリズム本体の境界条件や数値挙動を検証する unit テストでは `analysis::test_constants` または意味付きローカル定数を優先する。

## 呼び出し境界ルール

1. API入力トレランスは呼び出し元が `ToleranceSettings` を選択して渡す。
2. 下位処理は受け取った `tolerance` をそのまま伝播させる。
3. `T::EPSILON` は数値安定化の局所用途に限定し、ドメイン判定の既定値にしない。
4. 新規実装で互換層や別正本となるトレランス定義を追加しない。

## 数値安定化しきい値ルール

1. カーネル根幹のゼロ判定（ゼロベクトル長、分母ゼロ近傍、特異行列回避）は、アプリケーション設定値ではなく固定しきい値を使用する。
2. 固定しきい値は `foundation/analysis/src/consts.rs` に用途別の意味付き定数として定義し、暗黙の `T::EPSILON` 直書きを避ける。
3. `ToleranceSettings::distance_tolerance` は幾何意味判定（包含、近接、一致）に限定し、数値安定化ガードの既定値に流用しない。
4. 無次元判定（内積・外積誤差）には無次元しきい値を使用し、単位付き距離トレランスを混在させない。
5. `f64` 専用の極小固定値を `T::from_f64(...)` で generic に流用しない。`f32`/`f64` の両対応が必要な固定しきい値は、型別定義または `default_*` wrapper を経由して選択する。

## #671 実施結果: geo_nurbs 数値定数の型別方針

### 目的

- `geo_nurbs` で f64 前提値を暗黙流用せず、f32/f64 で「同じ意味の挙動」を得る参照経路を固定する。
- 数値定数の責務を `analysis` / `geo_contracts` / `geo_nurbs` で分離し、マジックナンバーを段階置換する。

### 参照入口の固定

| 用途カテゴリ | 既定参照入口 | 運用ルール |
| --- | --- | --- |
| カーネルゼロ判定（分母ゼロ近傍、退化ガード） | `default_kernel_numerical_zero_tolerance<T>()` | `geo_nurbs` の公開経路ではこれを優先し、`T::EPSILON` を既定値にしない |
| 幾何意味判定（距離/角度の一致・包含） | `ToleranceSettings<T>` 由来値 | 呼び出し境界で選択し、評価内部で新規既定値を作らない |
| 数値解法・積分しきい値 | `foundation/analysis/src/consts.rs` の意味付き定数 | 幾何意味判定の既定値としては再利用しない |
| テスト許容差（通常ケース） | `analysis::test_constants` | 生リテラルの常用を避ける |

### `geo_nurbs` のリテラル置換ルール

1. 実装コードの `1e-*` リテラルは、意味付き定数または `default_*` 参照へ置換する。
2. 例外的にリテラルを残す場合は、置換不可理由をコメントで明示する。
3. tests の境界ケースのみ、意図が明確なローカル定数を許可する。

### API 一貫性ルール（NURBS）

1. checked 入口は少なくとも非有限値（NaN/Inf）を fail-fast する。
2. domain 判定を省略するデフォルト実装は、互換維持の暫定ラッパであることを doc へ明示する。
3. checked/unchecked の責務差は trait定義コメントと実装で一致させる。

### 実施結果（#671）

1. `geo_nurbs` 実装コードの棚卸しと参照入口分類を確定した。
2. PR-A で `nurbs_curve_3d.rs` の公開経路退化判定を `default_kernel_numerical_zero_tolerance<T>()` へ統一した。
3. PR-B では移行段階として `lib.rs` に `constants::tolerance` / `constants::solver` の型別入口を導入し、`geo_nurbs` 内参照を段階的に切替した。
4. PR-C で未使用だった `constants::tolerance` を削除して `constants::solver` に集約し、docs と tests の整合を固定した。現行の参照正本は `constants::solver::*` である。

### 実装コード限定の棚卸し結果（#671 Step 1 確定）

対象は `model/geo_nurbs/src` 配下の実装コードのみとし、`#[cfg(test)]` 以降は除外した。

| 分類 | ファイル | 該当箇所 | 棚卸し時点 | 対応結果 |
| --- | --- | --- | --- | --- |
| カーネルゼロ判定 | `nurbs_curve_2d/transform.rs` | `default_kernel_numerical_zero_tolerance::<T>()` | 参照入口は方針準拠 | 維持 |
| カーネルゼロ判定 | `nurbs_curve_3d/transform.rs` | `default_kernel_numerical_zero_tolerance::<T>()` | 参照入口は方針準拠 | 維持 |
| カーネルゼロ判定 | `nurbs_surface_3d/transform.rs` | `default_kernel_numerical_zero_tolerance::<T>()` | 参照入口は方針準拠 | 維持 |
| カーネルゼロ判定 | `nurbs_curve_3d/extensions.rs` | `tolerance.max(default_kernel_numerical_zero_tolerance::<T>())` | 下限ガードとして方針準拠 | 維持 |
| 公開経路の退化判定 | `nurbs_curve_3d.rs` | `distance_sq <= T::EPSILON * T::EPSILON` | 公開経路で `T::EPSILON` 直接参照 | `default_kernel_numerical_zero_tolerance<T>()` 経由へ置換済み |
| 解法しきい値（f64固定） | `lib.rs` | `DEFAULT_TOLERANCE=1e-10`, `MIN_KNOT_INTERVAL=1e-12`, `NEWTON_TOLERANCE=1e-10`, `NEWTON_DIFF_STEP=1e-7`, `DERIVATIVE_STEP=1e-8` | 型非依存の f64 固定値が集約 | 実使用がある `constants::solver` の型別入口へ再配置し、旧f64互換定数と未使用入口は削除 |
| 数学係数（意味付き） | `nurbs_curve_2d.rs` | `powf(T::from_f64(1.5))` | 曲率式の指数係数 | 置換対象外（マジックナンバー扱いにしない） |
| 数学係数（意味付き） | `nurbs_surface_3d.rs` | `du / T::from_f64(2.0)`, `dv / T::from_f64(2.0)` | セル中心サンプリング係数 | 置換対象外（マジックナンバー扱いにしない） |

### 小PR分割（#671 完了記録）

1. PR-A: `nurbs_curve_3d.rs` の `T::EPSILON` 直接参照を `default_kernel_numerical_zero_tolerance<T>()` へ置換（完了）
2. PR-B: `lib.rs` の f64 固定解法定数を用途別に再配置し、`geo_nurbs` 内の参照を型別入口経由へ切替（完了）
3. PR-C: docs と tests の整合調整（置換後の意味と参照入口を固定）（完了）

### PR-C で固定した tests 契約

1. `constants::solver` の型別入口は f32/f64 それぞれで対応する定数値を返すこと。
2. `line_segment` の退化判定は kernel tolerance に基づき、f64 だけでなく f32 でも境界ケースを満たすこと。
3. `Err(String)` の文言に依存せず、失敗/成功の挙動を契約として検証すること。
4. 旧f64互換定数（`DEFAULT_TOLERANCE` など）へ依存せず、実使用される `constants::solver::*` 入口を正本として検証すること。

備考:

- `nurbs_curve_2d.rs` の `1.5` と `nurbs_surface_3d.rs` の `2.0` は幾何式由来の係数であり、トレランス系しきい値移行とは分離して扱う。

## 廃止ロードマップ

### フェーズ1（Issue #361 / #377）

- 本ドキュメントを整備。
- 旧互換層を廃止。

### フェーズ2（Issue #455）

- 単一正本の運用ルールと判定種別ルールを確定。
- 影響範囲の棚卸しと分割Issue化を完了。

### フェーズ3（分割Issueで実施）

- `geo_algorithms` の高頻度経路移行。
- `geo_primitives` / `geo_nurbs` の残存参照を移行。
- 残存参照排除と回帰テストで収束。

## #455 分割実行計画

1. ルール固定（文書正規化）
2. `geo_algorithms` 高頻度経路の移行
3. `geo_primitives` / `geo_nurbs` の残存参照移行
4. 収束（残存参照の排除、回帰確認）

## 運用ルール

- 新規コードでは `ToleranceSettings` を使用し、互換層APIを増やさない。
- `analysis::consts` は数値計算のための定数として扱い、幾何判定の正本にはしない。
- 既存コード移行時は、呼び出し境界でトレランス取得元を統一する。
- テスト値は `analysis::test_constants` を既定参照元とし、通常ケースで生の数値リテラルを直書きしない。
- 境界ケースや近接ケースで個別調整が必要なときは、テスト内に意味付きローカル定数を定義して使用する。
- 生の数値リテラルをテストで使用する場合は、共有定数や意味付きローカル定数へ置換できない理由をコメントで明記する。
- 検出: `scripts/check_test_literals.ps1`（`check_all_before_push.ps1` で実行）が、develop から分かれた後に試験のファイルへ足した行（まだ追跡していないファイルを含む）の、指数で書いた数値（`1e-9` など）を検出して失敗する。今ある直書きは対象にしない。定数の定義の行（複数行にわたる定義は、const の行から、行末が ; の行まで。既にある定義の途中に足した行も含む）・コメントの行は検出しない。数値のまま書く理由があるときは、理由をコメントに書き、行末に `test-literal-check: allow` を付ける

## 関連Issue

- #1465（許容誤差の種類と持ち主）
- #1357（モデルの許容誤差）
- #455
- #671
- #548
- #547
- #611
- #541
- #361
- #377
- #318
- #320
- #360
