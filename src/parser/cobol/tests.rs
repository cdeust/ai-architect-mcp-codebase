use super::parse;
use crate::parser::{IndexedParse, LABEL_CALL_SITE, LABEL_FUNCTION, LABEL_IMPORT};

const FILE: &str = "a.cbl";

fn property<'a>(node: &'a crate::parser::ExtractedNode, name: &str) -> &'a str {
    let mut properties = node.properties.iter();
    let found = properties.find(|(key, _)| key == name);
    found.map_or("", |(_, value)| value)
}

/// `KIND id start-end` of each function, without the name of the file and the prefix of the kind.
fn functions(read: &IndexedParse) -> Vec<String> {
    let nodes = read.parsed.nodes.iter();
    let functions = nodes.filter(|node| node.label == LABEL_FUNCTION);
    let written = functions.map(|node| {
        let kind = property(node, "body_kind").trim_start_matches("cobol_");
        let id = node.qualified_name.trim_start_matches("a.cbl::");
        format!("{kind} {id} {}-{}", node.start_line, node.end_line)
    });
    written.collect()
}

/// `place VERB name` of each site; `name OF section` and `start..name` where the statement says so.
fn sites(read: &IndexedParse) -> Vec<String> {
    let nodes = read.parsed.nodes.iter();
    let sites = nodes.filter(|node| node.label == LABEL_CALL_SITE);
    let written = sites.map(|node| {
        let (place, _) = node.qualified_name.rsplit_once("::call@").expect("a site");
        let place = place.trim_start_matches(FILE).trim_start_matches("::");
        let mut name = property(node, "callee_name").to_string();
        if !property(node, "receiver_hint").is_empty() {
            name = format!("{name} OF {}", property(node, "receiver_hint"));
        }
        if !property(node, "receiver_hint_via").is_empty() {
            name = format!("{}..{name}", property(node, "receiver_hint_via"));
        }
        format!("{place} {} {name}", property(node, "callee_shape"))
    });
    written.collect()
}

fn copies(read: &IndexedParse) -> Vec<(&str, &str, &str)> {
    let nodes = read.parsed.nodes.iter();
    let copies = nodes.filter(|node| node.label == LABEL_IMPORT);
    let written = copies.map(|node| {
        let (place, _) = node.qualified_name.split_once("::import:").expect("a copy");
        let place = place.trim_start_matches(FILE).trim_start_matches("::");
        (place, property(node, "path"), property(node, "alias"))
    });
    written.collect()
}

fn values(read: &IndexedParse) -> Vec<&str> {
    read.value_reads.iter().map(String::as_str).collect()
}

/// The text in the columns that the fixed format gives it: `*` and `-` at the start of a line go to the indicator.
fn fixed(text: &str) -> String {
    let lines = text.lines().map(|line| match line.chars().next() {
        Some(c @ ('*' | '-' | 'D')) if !line.starts_with("DATA") => {
            format!("000100{c}{}\n", &line[1..])
        }
        _ => format!("000100 {line}\n"),
    });
    lines.collect()
}

/// A program named `P` in the free format, with `body` as its procedure division from line 3 on.
fn program(body: &str) -> IndexedParse {
    let head = "identification division. program-id. p.\nprocedure division.\n";
    parse(&format!("{head}{body}"), FILE)
}

#[test]
fn a_program_has_its_sections_and_paragraphs() {
    let source = "IDENTIFICATION DIVISION.
PROGRAM-ID. PAY.
DATA DIVISION.
WORKING-STORAGE SECTION.
01  WS-TOTAL PIC 9(5)V99.
PROCEDURE DIVISION.
MAIN SECTION.
0000-START.
    PERFORM 1000-READ THRU 1000-EXIT.
    STOP RUN.
OTHER SECTION 50.
1000-READ.
    CONTINUE.
1000-EXIT.
    EXIT.
";
    let expected = [
        "program PAY 2-15",
        "section PAY::MAIN 7-10",
        "paragraph PAY::MAIN::0000-START 8-10",
        "section PAY::OTHER 11-15",
        "paragraph PAY::OTHER::1000-READ 12-13",
        "paragraph PAY::OTHER::1000-EXIT 14-15",
    ];
    for text in [fixed(source), source.to_lowercase()] {
        let read = parse(&text, FILE);
        assert_eq!(functions(&read), expected);
        assert_eq!(
            sites(&read),
            [
                "PAY start MAIN",
                "PAY::MAIN::0000-START perform 1000-READ",
                "PAY::MAIN::0000-START through 1000-READ..1000-EXIT",
            ]
        );
        assert_eq!(read.parsed.error_ranges, []);
    }
}

#[test]
fn a_file_can_hold_several_programs_and_a_program_others() {
    let source = "identification division.
program-id. outer.
procedure division.
main. call 'inner'. goback.
identification division.
program-id. inner is common program.
procedure division.
main. goback.
end program inner.
end program outer.
identification division.
function-id. twice.
procedure division.
main. goback.
end function twice.
program-id. last-one.
procedure division.
main. goback.
";
    let read = parse(source, FILE);
    assert_eq!(
        functions(&read),
        [
            "program OUTER 2-10",
            "paragraph OUTER::MAIN 4-5",
            "program OUTER::INNER 6-9",
            "paragraph OUTER::INNER::MAIN 8-9",
            "function TWICE 12-15",
            "paragraph TWICE::MAIN 14-15",
            "program LAST-ONE 16-18",
            "paragraph LAST-ONE::MAIN 18-18",
        ]
    );
    let nodes = read.parsed.nodes.iter();
    let common: Vec<&str> = nodes
        .filter(|node| property(node, "linkage") == "common")
        .map(|node| node.name.as_str())
        .collect();
    assert_eq!(common, ["INNER"]);
}

/// Without `END PROGRAM`, a program ends where the next one starts.
#[test]
fn programs_without_an_end_stand_beside_each_other() {
    let read = parse(
        "id division. program-id. a.\nprocedure division.\nx. goback.\nid division. program-id. b.\n",
        FILE,
    );
    let expected = ["program A 1-3", "paragraph A::X 3-3", "program B 4-4"];
    assert_eq!(functions(&read), expected);
}

#[test]
fn perform_runs_a_label_unless_it_repeats_what_follows() {
    let read = program(
        "main.
perform a. perform b of s. perform c 3 times. perform d until x = 1.
perform e varying i from 1 by 1 until i > 3.
perform 3 times display 'x' end-perform.
perform ws-n times display 'x' end-perform.
perform ws-n of ws-rec (i, 2) times display 'x' end-perform.
perform until x = 1 perform f end-perform.
perform with test after until x = 1 continue end-perform.
perform varying i from 1 by 1 until i > 3 continue end-perform.
perform move 1 to x end-perform.
perform g through h of s 2 times.
if x = 1 exit perform else exit perform cycle end-if.
",
    );
    let run: Vec<String> = ["a", "b OF s", "c", "d", "e", "f", "g"]
        .iter()
        .map(|name| format!("P::MAIN perform {}", name.to_uppercase()))
        .collect();
    let mut expected = vec!["P start MAIN".to_string()];
    expected.extend(run);
    expected.push("P::MAIN through G..H OF S".to_string());
    assert_eq!(sites(&read), expected);
}

#[test]
fn a_jump_names_its_labels() {
    let read = program(
        "main.
if x = 1 go to a else go b end-if.
go to c d of s, e depending on ws-n.
go to f display 'not a label'.
go to.
alter g to proceed to h go to g.
sort w on ascending key k input procedure is i thru j output procedure k.
xml parse doc processing procedure l.
",
    );
    let expected = [
        "P start MAIN",
        "P::MAIN go A",
        "P::MAIN go B",
        "P::MAIN go C",
        "P::MAIN go D OF S",
        "P::MAIN go E",
        "P::MAIN go F",
        "P::MAIN alter G",
        "P::MAIN go H",
        "P::MAIN go G",
        "P::MAIN perform I",
        "P::MAIN through I..J",
        "P::MAIN perform K",
        "P::MAIN perform L",
    ];
    assert_eq!(sites(&read), expected);
}

#[test]
fn a_call_names_a_program_or_a_value() {
    let read = program(
        "main.
call 'pgm1' using x. call \"Pgm2  \". call ws-pgm using x.
call static 'pgm3'. call 'pg' & 'm4'. call 'lib/pgm5'.
entry 'second' using x.
display 'after'.
",
    );
    assert_eq!(
        sites(&read),
        [
            "P start MAIN",
            "P::MAIN call PGM1",
            "P::MAIN call PGM2",
            "P::MAIN call_by_value WS-PGM",
            "P::MAIN call PGM3",
            "P::MAIN call_by_value pg",
            "P::MAIN call_by_value lib/pgm5",
            "P::SECOND start MAIN",
        ]
    );
    assert!(functions(&read).contains(&"entry P::SECOND 6-6".to_string()));
    assert_eq!(values(&read), ["AFTER", "M4", "PG", "Pgm2", "pgm1", "pgm3"]);
}

#[test]
fn a_function_of_the_user_is_called_by_its_name() {
    let source = "identification division. program-id. p.
environment division.
configuration section.
repository. function all intrinsic function twice function half as 'HALF'.
procedure division.
main. move twice(half(x)) to y. move function trim(z) to z.
";
    let read = parse(source, FILE);
    let expected = [
        "P start MAIN",
        "P::MAIN function TWICE",
        "P::MAIN function HALF",
    ];
    assert_eq!(sites(&read), expected);
}

/// A `CALL` of an item takes its name from a value of the program: every literal that can be one is kept.
#[test]
fn the_literals_that_can_name_a_program_are_values() {
    let source = "id division. program-id. p.
author. it's me, 'NOBODY'.
data division.
working-storage section.
01 ws-pgm pic x(8) value 'pgm1'.
01 ws-table. 05 filler pic x(8) value 'PGM2    '.
88 is-three value 'PGM3'.
01 ws-text pic x(20) value 'not a program'.
procedure division.
main. move \"PGM4\" to ws-pgm. set ws-ptr to entry 'PGM5'.
exec cics link program('PGM6') end-exec.
exec sql call lib.pgm7 (:ws-a) end-exec.
exec sql select a into :b from t where c = 'PGM8' end-exec.
call 'PGM9'. move '12' to x. move x'c1c2' to x.
";
    let read = parse(source, FILE);
    assert_eq!(
        values(&read),
        ["PGM1", "PGM2", "PGM3", "PGM4", "PGM5", "PGM6", "PGM7", "PGM8"]
    );
    assert_eq!(read.parsed.error_ranges, []);
}

#[test]
fn a_label_can_be_named_by_cics_and_by_sql() {
    let read = program(
        "main.
exec cics handle aid pf3(a) clear(b) end-exec.
exec cics handle condition notfnd(c) error end-exec.
exec cics handle abend program(pgm) end-exec.
exec cics handle abend label(d) end-exec.
exec cics send map('M1') end-exec.
exec sql whenever sqlerror go to e end-exec.
exec sql whenever not found goto :f end-exec.
exec sql whenever sqlwarning continue end-exec.
",
    );
    let names = ["A", "B", "C", "D", "E", "F"];
    let mut expected = vec!["P start MAIN".to_string()];
    expected.extend(names.iter().map(|name| format!("P::MAIN go {name}")));
    assert_eq!(sites(&read), expected);
}

#[test]
fn a_copy_says_its_file_and_its_replacements() {
    let source = "id division. program-id. p.
data division.
working-storage section.
copy WSDATA.
copy 'dir/names.cpy' replacing ==:tag:== by ==ws== leading ==old== by ==new==
  trailing ==-a== by ==== a of b (1) by c ==x y== by ==z==.
01 a. copy INNER in LIB suppress.
exec sql include sqlca end-exec.
procedure division.
main.
copy PARTS.
next-one. goback.
";
    let read = parse(source, FILE);
    assert_eq!(
        copies(&read),
        [
            ("P", "WSDATA", ""),
            (
                "P",
                "dir/names.cpy",
                ":TAG:=WS; leading OLD=NEW; trailing -A="
            ),
            ("P", "INNER", ""),
            ("P", "SQLCA", ""),
            ("P::MAIN", "PARTS", ""),
        ]
    );
    assert!(functions(&read).contains(&"paragraph P::NEXT-ONE 12-12".to_string()));
}

#[test]
fn the_name_rules_come_back_as_they_were_written() {
    let text = ":TAG:=WS; leading OLD-=NEW-; trailing -A=; X=Y";
    let rules = super::NameRules::read(text);
    assert_eq!(rules.to_string(), text);
    let renamed = [
        (":TAG:-INIT", "WS-INIT"),
        ("OLD-ONE", "NEW-ONE"),
        ("STEP-A", "STEP"),
        ("X", "Y"),
        ("X-1", "X-1"),
    ];
    for (name, expected) in renamed {
        assert_eq!(rules.renamed(name), expected);
    }
}

/// A copied file has no division of its own: labels, statements before any label, or data.
#[test]
fn a_copied_file_is_read_on_its_own() {
    let read = parse(
        ":TAG:-INIT.\n    PERFORM :TAG:-EXIT.\n:TAG:-EXIT. EXIT.\n",
        FILE,
    );
    let expected = ["paragraph (TAG)-INIT 1-2", "paragraph (TAG)-EXIT 3-3"];
    assert_eq!(functions(&read), expected);
    assert_eq!(sites(&read), ["(TAG)-INIT perform :TAG:-EXIT"]);

    let read = parse("    PERFORM A.\n    GO TO B.\n", FILE);
    assert_eq!(functions(&read), [""; 0]);
    assert_eq!(sites(&read), [" perform A", " go B"]);

    let read = parse(
        "01  REC.\n    05  A PIC X.\n    05  FILLER PIC X VALUE 'X'.\n",
        FILE,
    );
    assert_eq!(functions(&read), [""; 0]);
    assert_eq!(sites(&read), [""; 0]);
    assert_eq!(read.parsed.error_ranges, []);
}

#[test]
fn replace_changes_the_text_after_it() {
    let read = program(
        "main.
replace ==run-it== by ==perform a perform b== ==:x:== by ==my==.
run-it. perform :x:-c.
replace off.
run-it.
",
    );
    assert_eq!(
        sites(&read),
        [
            "P start MAIN",
            "P::MAIN perform A",
            "P::MAIN perform B",
            "P::MAIN perform MY-C",
        ]
    );
    let nodes = read.parsed.nodes.iter();
    let ids: std::collections::BTreeSet<&str> = nodes.map(|n| n.qualified_name.as_str()).collect();
    assert_eq!(ids.len(), read.parsed.nodes.len());
}

#[test]
fn the_fixed_format_ignores_its_margins_and_joins_its_lines() {
    let source = "000100 IDENTIFICATION DIVISION.                                         PERFORM
000200 PROGRAM-ID. P.
000300 PROCEDURE DIVISION.
000400 MAIN.
000500*    PERFORM NOT-ME.
000600D    PERFORM NOR-ME.
000700     CALL 'LONG
000800-    'NAME'. PERFORM A-LONG-
000900-        LABEL.                                                    X
001000     DISPLAY 'IT''S' *> PERFORM NOR-THIS.
001100/    PERFORM NOR-HERE.
";
    let read = parse(source, FILE);
    let expected = [
        "P start MAIN",
        "P::MAIN call LONGNAME",
        "P::MAIN perform A-LONG-LABEL",
    ];
    assert_eq!(sites(&read), expected);
    assert_eq!(read.parsed.error_ranges, []);
}

/// Four blanks and a word of two letters leave a blank in column 7, as a fixed line has.
#[test]
fn a_free_file_that_leaves_column_7_blank_is_free() {
    let source = format!("a.\n{}b.\n", "    go to b.\n".repeat(9));
    let read = parse(&source, FILE);
    assert_eq!(sites(&read), ["A go B"; 9]);
}

#[test]
fn a_directive_says_the_format() {
    let line = "a line of the free format, where the sequence number stands in the fixed one\n";
    let ordered = format!(
        "{}       >>SOURCE FORMAT IS FIXED\n000100 PROGRAM-ID. P.\n",
        format!("*> {line}").repeat(9)
    );
    assert_eq!(functions(&parse(&ordered, FILE)), ["program P 11-11"]);
    let free =
        "      $SET SOURCEFORMAT\"FREE\"\nprogram-id. p.\nprocedure division.\nmain. goback.\n";
    let expected = ["program P 2-4", "paragraph P::MAIN 4-4"];
    assert_eq!(functions(&parse(free, FILE)), expected);
    let options = format!("       CBL CICS('SP'),APOST\n{}", fixed("PROGRAM-ID. P."));
    assert_eq!(functions(&parse(&options, FILE)), ["program P 2-2"]);
}

#[test]
fn the_declaratives_are_not_where_the_program_starts() {
    let read = program(
        "declaratives.
errors section. use after standard error procedure on input. trouble. display 'x'.
end declaratives.
main section. first-one. goback.
",
    );
    assert_eq!(sites(&read), ["P start MAIN"]);
}

/// A program that starts with statements does not start with its first label.
#[test]
fn statements_before_the_first_label_are_of_the_program() {
    let read = program("perform a. goback.\na. exit.\n");
    assert_eq!(sites(&read), ["P perform A"]);
}

#[test]
fn what_is_not_read_is_said() {
    let open_literal = program("main. display 'open.\nperform a.\n");
    assert_eq!(open_literal.parsed.error_ranges, [(3, 3)]);
    assert!(sites(&open_literal).contains(&"P::MAIN perform A".to_string()));
    let open_block = program("main.\nexec sql select a\nperform a.\n");
    assert_eq!(open_block.parsed.error_ranges, [(4, 5)]);
    let no_cobol = parse("//JOB1 JOB (ACCT)\n//STEP1 EXEC PGM=IEFBR14\n", FILE);
    assert_eq!(no_cobol.parsed.error_ranges, [(1, 2)]);
    assert_eq!(parse("", FILE).parsed.error_ranges, []);
    let statements_alone = fixed("     if a = 1\n         move 2 to a\n     end-if\n");
    assert_eq!(parse(&statements_alone, FILE).parsed.error_ranges, []);
}

/// What the reader keeps stays in proportion to the file, whatever stands in it.
#[test]
fn a_file_that_is_no_program_costs_no_more_than_its_size() {
    const TIMES: usize = 4000;
    let nested = |i: usize| format!("program-id. p{i}.\n");
    let ends = |i: usize| format!("end program p{i}.\n");
    let opened: String = (0..TIMES)
        .map(nested)
        .chain((0..TIMES).rev().map(ends))
        .collect();
    let long_name = "a".repeat(100_000);
    let grown = format!(
        "replace {}.\n{}",
        "==a== by ==a a a a a a a a== ".repeat(9),
        "a ".repeat(TIMES)
    );
    let sources = [
        opened,
        format!("{long_name}.\n{}", "perform b.\n".repeat(TIMES)),
        grown,
        "a. ".repeat(TIMES),
        "perform ".repeat(TIMES),
        "exec ".repeat(TIMES),
        "copy a replacing ".repeat(TIMES),
        "go to a a ".repeat(TIMES),
    ];
    for source in sources {
        let nodes = parse(&source, FILE).parsed.nodes;
        let kept: usize = nodes.iter().map(|node| node.qualified_name.len()).sum();
        assert!(kept < 80 * source.len(), "{kept} for {}", source.len());
    }
}
