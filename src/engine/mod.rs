// SPDX-License-Identifier: MIT
//! Orchestrates single-file classification, rule evaluation, and streaming Vale batching.

mod file;
mod pipeline;

pub(crate) use file::classify_source;
#[cfg(test)]
pub(crate) use file::{markdown_findings, source_findings};
#[cfg(test)]
pub(crate) use pipeline::run_with_pool;
pub(crate) use pipeline::{Reuse, check_text, check_text_for_fix, run, run_for_fix};

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::config::{Config, Resolver};
    use crate::rules::BUILTIN_RULES;
    use crate::vale::ValePool;

    use super::{check_text, classify_source, run, run_with_pool};
    use crate::comments::extract::comments_of;
    use crate::document::Place;
    use crate::vale::{prepare_vale_styles, read_prose};

    #[test]
    fn builtin_rule_docs_trigger_on_bad_and_pass_on_good() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let mut paths = Vec::new();
        let mut texts = BTreeMap::new();
        let mut pairs = Vec::new();
        for (idx, rule) in BUILTIN_RULES.iter().enumerate() {
            let doc = rule.doc();
            let bad_key = format!("bad_{idx}_{}", doc.name);
            let good_key = format!("good_{idx}_{}", doc.name);
            paths.push(bad_key.clone());
            paths.push(good_key.clone());
            texts.insert(bad_key.clone(), doc.bad);
            texts.insert(good_key.clone(), doc.good);
            pairs.push((rule.id(), bad_key, good_key));
        }
        let mut resolver = Resolver::new(dir.path().to_path_buf(), Some(Config::default()));
        let found = run(dir.path(), &paths, &mut resolver, &texts)?;
        for (id, bad_key, good_key) in pairs {
            assert!(
                found.iter().any(|(path, finding)| path == &bad_key && finding.rule == id),
                "expected built-in rule {id} to fire on bad doc"
            );
            assert!(
                !found.iter().any(|(path, finding)| path == &good_key && finding.rule == id),
                "expected built-in rule {id} not to fire on good doc"
            );
        }
        Ok(())
    }

    #[test]
    fn comments_and_markdown_share_a_vale_batch() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let texts = BTreeMap::from([
            ("a.py".to_string(), "# Do not leave out a step.\n".to_string()),
            ("b.md".to_string(), "Do not leave out a step.\n".to_string()),
        ]);
        let paths: Vec<String> = texts.keys().cloned().collect();
        let mut resolver = Resolver::new(dir.path().to_path_buf(), Some(Config::default()));
        let mut vale = ValePool::new();
        let found = run_with_pool(dir.path(), &paths, &mut resolver, &texts, &mut vale)?;
        let phrasal: Vec<&str> =
            found.iter().filter(|(_, finding)| finding.rule == "PhrasalVerbs").map(|(path, _)| path.as_str()).collect();
        assert_eq!(phrasal, ["a.py", "b.md"]);
        assert_eq!(vale.calls, 1);
        Ok(())
    }

    #[test]
    fn three_backticks_in_a_line_open_a_code_span() -> Result<(), Box<dyn std::error::Error>> {
        let text = "# The ```cpp block, then the ```text block.\n";
        let config = Config::default();
        let comments = comments_of("a.py", text).ok_or("expected Python comments")?;
        let source = classify_source("a.py", text, &config, comments);
        let segments = BTreeMap::from([("a.py".to_string(), source.classified.segments)]);
        let lines = BTreeMap::from([("a.py".to_string(), source.lines.as_slice())]);
        let (views, _) = read_prose(&prepare_vale_styles()?, &segments, &lines, &config.terms)?;
        let units: Vec<(&str, Option<Place>)> =
            views["a.py"].units.iter().map(|unit| (unit.text.as_str(), unit.place(0))).collect();
        let masked = format!("The {}text block.", "*".repeat(19));
        assert_eq!(units, [(masked.as_str(), Some(Place::new(1, 2)))]);
        Ok(())
    }

    #[test]
    fn check_text_matches_run_for_code_markdown_excluded_and_unsupported() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let cfg = Config { exclude: vec!["skip.py".to_string()], ..Config::default() };
        let mut vale = ValePool::new();

        let py_text = "# This should hold one item; and more.\n";
        let md_text = "Note that the parser works. Second sentence.\n";
        let py_direct = check_text("a.py", py_text, &cfg, &mut vale)?;
        let md_direct = check_text("b.md", md_text, &cfg, &mut vale)?;
        assert_ne!(py_direct, Vec::new());
        assert_ne!(md_direct, Vec::new());
        assert_eq!(check_text("skip.py", py_text, &cfg, &mut vale)?, Vec::new());
        assert_eq!(check_text("data.bin", "binary\n", &cfg, &mut vale)?, Vec::new());

        let mut resolver = Resolver::new(dir.path().to_path_buf(), Some(cfg));
        let texts = BTreeMap::from([("a.py".to_string(), py_text.to_string())]);
        let run_py: Vec<_> = run(dir.path(), &["a.py".to_string()], &mut resolver, &texts)?
            .into_iter()
            .map(|(_, finding)| finding)
            .collect();
        assert_eq!(py_direct, run_py);

        let md_texts = BTreeMap::from([("b.md".to_string(), md_text.to_string())]);
        let run_md: Vec<_> = run(dir.path(), &["b.md".to_string()], &mut resolver, &md_texts)?
            .into_iter()
            .map(|(_, finding)| finding)
            .collect();
        assert_eq!(md_direct, run_md);
        Ok(())
    }
}
