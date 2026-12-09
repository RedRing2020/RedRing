use super::*;
use crate::progress::keep_going;
use std::ops::ControlFlow;

/// 試験の STEP のファイル（AP214 のヘッダ、単純・複合のエンティティ、いろいろな引数）。エンティティの番号の
/// 印 `#` は `%` で書き、`step` で直して使う（ソースコードの検査で、別の番号と見分けられないため）
const TEMPLATE: &str = "ISO-10303-21;
HEADER;
/* 注釈は飛ばす */
FILE_DESCRIPTION(('a sample'),'2;1');
FILE_NAME('part.stp','2026-11-16T00:00:00',('author'),(''),'','','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 3 1 1 }'));
ENDSEC;
DATA;
%20=CARTESIAN_POINT('origin',(0.,-1.5,2.5E-3));
%3=PRODUCT('It''s a part','\\X2\\90E8\\X0\\\\X\\E9',$,(%20,*));
%10=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));
%11=MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),%10);
%12=BINARY_THING(\"0FF\",.T.,-7);
ENDSEC;
END-ISO-10303-21;
";

/// `%` を、エンティティの番号の印 `#` に直した STEP の文
fn step(text: &str) -> String {
    text.replace('%', "#")
}

fn sample() -> String {
    step(TEMPLATE)
}

fn parse_text(text: &str) -> Result<StepFile, SyntaxError> {
    parse(text.as_bytes(), &Limits::default(), &mut keep_going)
}

fn record(file: &StepFile, id: u64) -> &Record {
    &file.entities[&id].records()[0]
}

#[test]
fn a_file_becomes_an_entity_table_in_number_order() {
    let file = parse_text(&sample()).unwrap();

    assert_eq!(
        file.schemas,
        vec!["AUTOMOTIVE_DESIGN { 1 0 10303 214 3 1 1 }"]
    );
    assert_eq!(
        file.entities.keys().copied().collect::<Vec<_>>(),
        vec![3, 10, 11, 12, 20]
    );
    assert!(file.duplicates.is_empty());

    let point = record(&file, 20);
    assert_eq!(&*point.name, "CARTESIAN_POINT");
    assert_eq!(
        point.parameters[..],
        [
            Parameter::String("origin".into()),
            Parameter::List(Box::new([
                Parameter::Real(0.0),
                Parameter::Real(-1.5),
                Parameter::Real(2.5e-3),
            ])),
        ]
    );
}

#[test]
fn every_kind_of_parameter_is_read() {
    let file = parse_text(&sample()).unwrap();

    // 文字列の '' と、\X2\（UTF-16）・\X\（ISO 8859-1）のエスケープ、$・* と参照
    assert_eq!(
        record(&file, 3).parameters[..],
        [
            Parameter::String("It's a part".into()),
            Parameter::String("部é".into()),
            Parameter::Unset,
            Parameter::List(Box::new([Parameter::Reference(20), Parameter::Derived])),
        ]
    );
    // 型つきの値
    assert_eq!(
        record(&file, 11).parameters[0],
        Parameter::Typed(Box::new(TypedParameter {
            name: "LENGTH_MEASURE".into(),
            value: Parameter::Real(25.4),
        }))
    );
    // バイナリ・列挙・整数
    assert_eq!(
        record(&file, 12).parameters[..],
        [
            Parameter::Binary("0FF".into()),
            Parameter::Enumeration("T".into()),
            Parameter::Integer(-7),
        ]
    );
}

#[test]
fn a_complex_entity_has_several_records() {
    let file = parse_text(&sample()).unwrap();
    let names: Vec<&str> = file.entities[&10]
        .records()
        .iter()
        .map(|record| &*record.name)
        .collect();

    assert_eq!(names, vec!["LENGTH_UNIT", "NAMED_UNIT", "SI_UNIT"]);
    assert_eq!(
        file.entities[&10].records()[2].parameters[..],
        [
            Parameter::Enumeration("MILLI".into()),
            Parameter::Enumeration("METRE".into()),
        ]
    );
}

#[test]
fn the_same_names_share_one_area() {
    let text = sample().replace(
        &step("%12=BINARY_THING(\"0FF\",.T.,-7);"),
        &step("%12=BINARY_THING(\"0FF\",.T.,-7);\n%13=BINARY_THING(\"1\",.T.,LENGTH_MEASURE(1.));"),
    );
    let file = parse_text(&text).unwrap();
    let (first, second) = (record(&file, 12), record(&file, 13));

    assert!(Arc::ptr_eq(&first.name, &second.name));
    let (Parameter::Enumeration(first_value), Parameter::Enumeration(second_value)) =
        (&first.parameters[1], &second.parameters[1])
    else {
        panic!("enumerations are expected");
    };
    assert!(Arc::ptr_eq(first_value, second_value));
    let (Parameter::Typed(first_typed), Parameter::Typed(second_typed)) =
        (&record(&file, 11).parameters[0], &second.parameters[2])
    else {
        panic!("typed values are expected");
    };
    assert!(Arc::ptr_eq(&first_typed.name, &second_typed.name));
}

#[test]
fn a_repeated_number_keeps_the_first_entity() {
    let text = sample().replace(&step("%12=BINARY_THING"), &step("%3=BINARY_THING"));
    let file = parse_text(&text).unwrap();

    assert_eq!(&*record(&file, 3).name, "PRODUCT");
    assert_eq!(file.duplicates, vec![3]);
}

#[test]
fn a_byte_order_mark_and_several_data_sections_are_accepted() {
    let text = sample().replace(
        "ENDSEC;\nEND-ISO-10303-21;",
        &step(
            "ENDSEC;\nANCHOR;\n<anything> = %3;\nENDSEC;\nDATA;\n%30=FACE_BOUND($,.F.);\nENDSEC;\nEND-ISO-10303-21;",
        ),
    );
    let mut bytes = b"\xEF\xBB\xBF".to_vec();
    bytes.extend_from_slice(text.as_bytes());

    let file = parse(&bytes, &Limits::default(), &mut keep_going).unwrap();
    assert!(file.entities.contains_key(&3));
    assert!(file.entities.contains_key(&30));
}

#[test]
fn escapes_are_decoded_or_kept_as_written() {
    assert_eq!(text::decode(br"a\\b"), "a\\b");
    assert_eq!(text::decode(br"\S\a"), "\u{e1}");
    assert_eq!(text::decode(br"\X4\0001F600\X0\"), "\u{1F600}");
    assert_eq!(text::decode(br"\PA\x"), "x");
    // 閉じていない \X2\ と、知らないエスケープは書かれたとおり
    assert_eq!(text::decode(br"\X2\90E8"), "\\X2\\90E8");
    assert_eq!(text::decode(br"\Q"), "\\Q");
    // UTF-8 として読めないバイトだけを ISO 8859-1 として読み、読める部分はそのまま
    assert_eq!(text::decode(b"caf\xE9"), "caf\u{e9}");
    assert_eq!(
        text::decode(
            "部品"
                .as_bytes()
                .iter()
                .chain(b"\xFF")
                .copied()
                .collect::<Vec<_>>()
                .as_slice()
        ),
        "部品\u{ff}"
    );
    // \X2\・\X4\ の中の直せない組は、置き換え文字
    assert_eq!(text::decode(br"\X2\00E9ZZZZ0041\X0\"), "\u{e9}\u{fffd}A");
    assert_eq!(text::decode(br"\X2\00E\X0\"), "\u{fffd}");
}

#[test]
fn limits_stop_large_or_deep_input() {
    let limits = |change: fn(&mut Limits)| {
        let mut limits = Limits::default();
        change(&mut limits);
        limits
    };
    let kind = |limits: Limits| {
        parse(sample().as_bytes(), &limits, &mut keep_going)
            .unwrap_err()
            .kind
    };

    assert_eq!(
        kind(limits(|l| l.max_bytes = 10)),
        SyntaxErrorKind::TooLarge
    );
    assert_eq!(
        kind(limits(|l| l.max_table_bytes = 500)),
        SyntaxErrorKind::TableTooLarge
    );
    assert_eq!(kind(limits(|l| l.max_depth = 1)), SyntaxErrorKind::TooDeep);
    assert_eq!(
        kind(limits(|l| l.max_records = 2)),
        SyntaxErrorKind::TooManyRecords
    );
}

#[test]
fn malformed_input_is_an_error_with_its_line() {
    let error = |text: &str| parse_text(text).unwrap_err();

    assert_eq!(
        error("HEADER;").kind,
        SyntaxErrorKind::Unexpected("ISO-10303-21")
    );
    assert_eq!(
        error("ISO-10303-21;\nHEADER;\n").kind,
        SyntaxErrorKind::UnexpectedEnd
    );
    assert_eq!(
        error(
            "ISO-10303-21;
HEADER;
FILE_NAME('part"
        )
        .kind,
        SyntaxErrorKind::Unterminated
    );
    assert_eq!(
        error(
            "ISO-10303-21;
HEADER;
/* comment"
        )
        .kind,
        SyntaxErrorKind::Unterminated
    );
    let too_big = sample().replace("2.5E-3", "1.0E999");
    let too_big = error(&too_big);
    assert_eq!(too_big.kind, SyntaxErrorKind::InvalidNumber);
    assert_eq!(too_big.line, 9);
    let overflow = sample().replace("-7", "99999999999999999999");
    assert_eq!(error(&overflow).kind, SyntaxErrorKind::InvalidNumber);
    let stray = sample().replace(&step("%11="), &step("%11=@"));
    assert_eq!(error(&stray).kind, SyntaxErrorKind::Unexpected("a token"));
}

#[test]
fn truncated_or_changed_input_never_panics() {
    let sample = sample();
    let bytes = sample.as_bytes();
    // どこで切っても、読めるか、エラーを返す
    for end in 0..bytes.len() {
        let _ = parse(&bytes[..end], &Limits::default(), &mut keep_going);
    }
    // 1 バイトずつ、いろいろな値に替えても同じ
    for position in 0..bytes.len() {
        for replacement in [b'(', b')', b'\'', b'#', b';', b'\\', b'.', 0x00, 0xFF] {
            let mut changed = bytes.to_vec();
            changed[position] = replacement;
            let _ = parse(&changed, &Limits::default(), &mut keep_going);
        }
    }
    // 深い入れ子も、上限で止まる
    let deep = format!(
        "ISO-10303-21;HEADER;ENDSEC;DATA;{}=A({}{});ENDSEC;END-ISO-10303-21;",
        step("%1"),
        "(".repeat(100_000),
        ")".repeat(100_000)
    );
    assert_eq!(
        parse_text(&deep).unwrap_err().kind,
        SyntaxErrorKind::TooDeep
    );
}

#[test]
fn line_breaks_inside_strings_and_binaries_are_dropped() {
    let text = sample()
        .replace("'origin'", "'ori\r\ngin'")
        .replace("\"0FF\"", "\"0F\nF\"");
    let file = parse_text(&text).unwrap();

    assert_eq!(
        record(&file, 20).parameters[0],
        Parameter::String("origin".into())
    );
    assert_eq!(
        record(&file, 12).parameters[0],
        Parameter::Binary("0FF".into())
    );
    // バイナリの中の 16 進でない文字は、置けない文字
    let wrong = sample().replace("\"0FF\"", "\"0FG\"");
    assert_eq!(
        parse_text(&wrong).unwrap_err().kind,
        SyntaxErrorKind::Unexpected("a binary digit")
    );
}

#[test]
fn a_skipped_section_ends_only_at_its_own_endsec() {
    // 文字列・参照先の名前の中の ENDSEC; は終わりではなく、ENDSEC と ; の間の空白・注釈は飛ばす
    let text = sample().replace(
        "ENDSEC;\nEND-ISO-10303-21;",
        &step(
            "ENDSEC;\nREFERENCE;\n%40 = <other.stp#ENDSEC;>;\n%41 = 'ENDSEC;';\nENDSEC /* end */ ;\nDATA;\n%30=FACE_BOUND($,.F.);\nENDSEC;\nEND-ISO-10303-21;",
        ),
    );
    let file = parse_text(&text).unwrap();

    assert!(file.entities.contains_key(&30));
    assert!(!file.entities.contains_key(&40));
}

#[test]
fn line_numbers_count_cr_only_line_breaks() {
    let text = sample().replace('\n', "\r").replace("2.5E-3", "1.0E999");
    assert_eq!(parse_text(&text).unwrap_err().line, 9);
}

/// 点のエンティティ `count` 個の STEP の文
fn many_points(count: usize) -> String {
    let data: String = (1..=count)
        .map(|id| {
            format!(
                "%{id}=CARTESIAN_POINT('',(0.,0.,0.));
"
            )
        })
        .collect();
    step(&format!(
        "ISO-10303-21;
HEADER;
FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));
ENDSEC;
DATA;
{data}ENDSEC;
END-ISO-10303-21;
"
    ))
}

#[test]
fn progress_is_reported_at_each_interval_of_entities() {
    let count = 2 * ENTITY_INTERVAL + 10;
    let text = many_points(count);
    let mut reports = Vec::new();
    let file = parse(text.as_bytes(), &Limits::default(), &mut |done, total| {
        reports.push((done, total));
        ControlFlow::Continue(())
    })
    .unwrap();

    assert_eq!(file.entities.len(), count);
    // 区切りごとに 1 回、読んだバイトの数と全体のバイトの数を知らせる
    assert_eq!(reports.len(), 2);
    assert!(reports.iter().all(|&(_, total)| total == text.len()));
    assert!(reports[0].0 < reports[1].0 && reports[1].0 < text.len());
}

#[test]
fn parsing_stops_when_the_progress_closure_breaks() {
    let text = many_points(2 * ENTITY_INTERVAL + 10);
    let mut reports = 0;
    let error = parse(text.as_bytes(), &Limits::default(), &mut |_, _| {
        reports += 1;
        ControlFlow::Break(())
    })
    .unwrap_err();

    assert_eq!(error.kind, SyntaxErrorKind::Cancelled);
    // 初めの区切りで止まり、その先は読まない
    assert_eq!(reports, 1);
    assert_eq!(error.line, 5 + ENTITY_INTERVAL);
}
