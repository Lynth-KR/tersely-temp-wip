//! Temporary differential harness (not committed).
use super::*;
use crate::comments::doc_formats::Role;
use crate::document::places_of;

fn cases(path: &str) -> Vec<Vec<String>> {
    let text = std::fs::read_to_string(path).unwrap();
    text.split("\x1e\n").filter(|c| !c.is_empty()).map(|c| c.lines().map(str::to_string).collect()).collect()
}

#[test]
#[ignore]
fn harness_rdoc() {
    let (Ok(input), Ok(output)) = (std::env::var("RDOC_CASES"), std::env::var("RDOC_OUT")) else { return };
    let mut out = String::new();
    for case in cases(&input) {
        let texts: Vec<&str> = case.iter().map(String::as_str).collect();
        let marks = rdoc::marks(&texts);
        let line: String = texts
            .iter()
            .zip(marks)
            .map(|(t, m)| match m {
                _ if is_empty(t) || !t.contains(" Z") => '-',
                Some(rdoc::Mark::Verbatim) => 'c',
                Some(rdoc::Mark::Syntax) => 's',
                Some(rdoc::Mark::Heading(_) | rdoc::Mark::Label(_)) | None => 'p',
            })
            .collect();
        out.push_str(&line);
        out.push('\n');
    }
    std::fs::write(output, out).unwrap();
}

#[test]
#[ignore]
fn harness_yard() {
    let (Ok(input), Ok(output)) = (std::env::var("YARD_CASES"), std::env::var("YARD_OUT")) else { return };
    let mut out = String::new();
    for case in cases(&input) {
        let mut rows: Vec<Row> =
            case.iter().enumerate().map(|(i, t)| Row::new(i + 1, t.clone(), places_of(t, 0), "#")).collect();
        read_yard(&mut rows, &Tags::default());
        let line: String = rows
            .iter()
            .map(|r| match r.role {
                _ if is_empty(&r.text) || !r.text.contains(" Z") => '-',
                Some(Role::Code) => 'c',
                Some(Role::Markup) => 'm',
                Some(Role::Prose) | None => 'p',
            })
            .collect();
        out.push_str(&line);
        out.push('\n');
    }
    std::fs::write(output, out).unwrap();
}

#[test]
#[ignore]
fn harness_matches() {
    use crate::comments::classify::blocks;
    use crate::comments::extract::{comments_of, language_of};
    let (Ok(input), Ok(output)) = (std::env::var("FILES"), std::env::var("MATCH_OUT")) else { return };
    let mut out = String::new();
    for path in std::fs::read_to_string(input).unwrap().lines() {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let Some(comments) = comments_of(path, &text) else { continue };
        let lines: Vec<String> = text.lines().map(ToString::to_string).collect();
        let language = language_of(path);
        let style = DocStyle::default();
        for block in blocks(&lines, &comments, language, Some(style)) {
            let first = &comments[&block[0]];
            if !Yard.markers().contains(&first.marker.as_str()) {
                continue;
            }
            if Yard.matches(style, &lines, &block) {
                out.push_str(&format!("{path}\t{}\t{}\n", block[0], block[block.len() - 1]));
            }
        }
    }
    std::fs::write(output, out).unwrap();
}
