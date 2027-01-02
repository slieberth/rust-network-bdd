//! Static feature check: parses Gherkin and matches every step against the
//! registered step definitions without executing anything.
use std::{fs, path::{Path, PathBuf}};

use cucumber::{World as _, feature::Ext as _, gherkin::{Feature, GherkinEnv, Step}};

use crate::TestWorld;

fn collect(path: &Path, files: &mut Vec<PathBuf>) {
    if path.is_dir() {
        for entry in fs::read_dir(path).expect("Cannot read feature directory") {
            collect(&entry.expect("Cannot read directory entry").path(), files);
        }
    } else if path.extension().is_some_and(|ext| ext == "feature") {
        files.push(path.to_owned());
    }
}

/// Returns true when all features parse and every step has exactly one definition.
pub fn check(path: &Path) -> bool {
    let steps = TestWorld::collection();
    let mut files = Vec::new();
    collect(path, &mut files);
    files.sort();

    let (mut checked, mut errors) = (0usize, 0usize);
    for file in &files {
        let feature = match Feature::parse_path(file, GherkinEnv::default()) {
            Ok(feature) => feature,
            Err(error) => {
                errors += 1;
                eprintln!("{}: PARSE ERROR: {error}", file.display());
                continue;
            }
        };
        // Scenario Outlines: replace <placeholders> with their Examples rows.
        let feature = match feature.expand_examples() {
            Ok(feature) => feature,
            Err(error) => {
                errors += 1;
                eprintln!("{}: EXAMPLES ERROR: {error}", file.display());
                continue;
            }
        };
        let rules = &feature.rules;
        let all = feature.background.iter().flat_map(|b| &b.steps)
            .chain(feature.scenarios.iter().flat_map(|s| &s.steps))
            .chain(rules.iter().flat_map(|r| r.background.iter().flat_map(|b| &b.steps)))
            .chain(rules.iter().flat_map(|r| r.scenarios.iter().flat_map(|s| &s.steps)));
        for step in all {
            checked += 1;
            let problem = match steps.find(step) {
                Ok(Some(_)) => continue,
                Ok(None) => "UNDEFINED",
                Err(_) => "AMBIGUOUS",
            };
            errors += 1;
            report(file, step, problem);
        }
    }
    println!("BDD lint: {} file(s), {checked} step(s), {errors} error(s)", files.len());
    errors == 0 && checked > 0
}

fn report(file: &Path, step: &Step, problem: &str) {
    eprintln!("{}:{}: {problem}: {}{}", file.display(), step.position.line, step.keyword, step.value);
}
