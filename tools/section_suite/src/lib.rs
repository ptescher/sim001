//! One section of `expectations/`, for the tests of the program that the section is about.
//!
//! [`Acceptance::load`] plans the tests of the whole spec: it searches the states of every section,
//! about a minute of CPU. Each acceptance suite runs the tests of one section, and a section uses
//! only the rules under its own top-level section. So [`load`] reads the whole spec (the sections
//! share their vocabulary), and leaves the rules and the stories of the other sections out before
//! the search. The tests are the same: see `a_section_alone_has_the_same_tests` below.
//!
//! What the whole spec says (conflicts, coverage, how a section is reached from another) is
//! `expectation check expectations`, which CI runs once.

use expectation_harness::Acceptance;
use expectation_language::load_dir_for;
use std::path::{Path, PathBuf};

/// The repository's spec.
pub fn spec_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../expectations")
}

/// The tests of the top-level section `slug` (the generated ones too), for `platform` (`None`: the
/// default one). Panics with every diagnostic if the spec has an error.
pub fn load(slug: &str, platform: Option<&str>) -> Acceptance {
    let mut loaded = load_dir_for(&spec_dir(), platform).expect("the spec");
    let suite = &mut loaded.suite;
    let top = suite.sections.iter().find(|s| s.slug == slug).unwrap_or_else(|| panic!("no section {slug}")).id;
    let ours = suite.subtree(top);
    // How a page is reached from another one is a test, and it belongs to the section it starts in.
    let follows_ours: Vec<bool> = suite
        .sections
        .iter()
        .map(|s| ours.contains(&s.id) && expectation_graph::followed(suite, s).is_some_and(|f| ours.contains(&f)))
        .collect();
    for (s, keep) in suite.sections.iter_mut().zip(follows_ours) {
        if !keep {
            s.follows = None;
        }
        if !ours.contains(&s.id) {
            s.features.clear();
            s.stories.clear();
        }
    }
    for s in suite.stories.iter_mut().filter(|s| !ours.contains(&s.section)) {
        s.scenarios.clear();
    }
    let mut a = Acceptance::from_loaded(loaded).unwrap_or_else(|e| panic!("{e}")).with_coverage();
    a.plans.retain(|p| ours.contains(&p.section));
    assert!(!a.plans.is_empty(), "{slug} has no tests:\n{}", a.render_diagnostics());
    a
}

/// For a suite that saves its results: the docs directory that `SIM001_DOCS` names, if it does. The
/// results go into the manual of the whole spec, so this is the whole spec.
pub fn load_for_docs(slug: &str, platform: Option<&str>) -> (Acceptance, Option<PathBuf>) {
    let Some(docs) = std::env::var("SIM001_DOCS").ok().map(PathBuf::from) else { return (load(slug, platform), None) };
    let a = match platform {
        Some(p) => Acceptance::load_for(spec_dir(), p),
        None => Acceptance::load(spec_dir()),
    };
    (a.unwrap_or_else(|e| panic!("{e}")).with_coverage(), Some(docs))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every section, planned alone and with the whole spec. About a minute of CPU for each
    /// platform, so it is not part of the usual run: `cargo test --release -p section_suite -- --ignored`
    /// after a change here, or of the version of `expectation`.
    fn same_tests(platform: Option<&str>) {
        let all = match platform {
            Some(p) => Acceptance::load_for(spec_dir(), p),
            None => Acceptance::load(spec_dir()),
        };
        let all = all.unwrap_or_else(|e| panic!("{e}")).with_coverage();
        let mut wrong = vec![];
        for s in all.suite.sections.iter().filter(|s| s.parent.is_some() && all.suite.top_of(s.id) == s.id) {
            let ours = all.suite.subtree(s.id);
            // How the next section is reached (`Follows:`) is a claim about two sections.
            let reaches_another = |p: &expectation_story::Plan| matches!(p.origin, expectation_story::Origin::Reaching { section } if !ours.contains(&section));
            let want: Vec<String> = all
                .plans
                .iter()
                .filter(|p| ours.contains(&p.section) && !reaches_another(p))
                .map(|p| format!("{p:?}"))
                .collect();
            if want.is_empty() {
                continue;
            }
            let got: Vec<String> = load(&s.slug, platform).plans.iter().map(|p| format!("{p:?}")).collect();
            println!("{platform:?} {}: {} tests, {} alone", s.slug, want.len(), got.len());
            for p in want.iter().filter(|p| !got.contains(p)) {
                wrong.push(format!("{}: missing or other alone: {}", s.slug, &p[..p.len().min(400)]));
            }
            for p in got.iter().filter(|p| !want.contains(p)) {
                wrong.push(format!("{}: only alone: {}", s.slug, &p[..p.len().min(400)]));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    #[ignore = "a minute of CPU"]
    fn a_section_alone_has_the_same_tests() {
        same_tests(None);
    }

    #[test]
    #[ignore = "a minute of CPU"]
    fn a_section_alone_has_the_same_tests_in_the_sim() {
        same_tests(Some("sim"));
    }

    #[test]
    #[ignore = "a minute of CPU"]
    fn a_section_alone_has_the_same_tests_on_ios() {
        same_tests(Some("iOS"));
    }
}
