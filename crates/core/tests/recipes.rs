//! Checks the recipes shipped in the repository's `recipes/` directory.

use std::path::PathBuf;
use wslagent_core::recipe::{self, RecipeStatus};

fn recipes_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../recipes")
}

#[test]
fn all_shipped_recipes_pass_validation() {
    let issues = recipe::validate_dir(&recipes_dir()).unwrap();
    assert!(issues.is_empty(), "{issues:#?}");
}

#[test]
fn shipped_recipes_load() {
    let recipes = recipe::load_dir(&recipes_dir()).unwrap();
    assert!(recipes.len() >= 10);
    assert!(
        recipes.windows(2).all(|w| w[0].id < w[1].id),
        "sorted by id"
    );

    let claude = recipes.iter().find(|r| r.id == "claude-code").unwrap();
    assert_eq!(claude.bin, "claude");
    assert_eq!(claude.install_hosts(), vec!["claude.ai"]);

    let gemini = recipes.iter().find(|r| r.id == "gemini-cli").unwrap();
    assert_eq!(gemini.status, RecipeStatus::Deprecated);
    assert_eq!(gemini.replaced_by.as_deref(), Some("antigravity-cli"));
    assert!(!gemini.is_listed_by_default());

    let openclaw = recipes.iter().find(|r| r.id == "openclaw").unwrap();
    assert!(openclaw.requires.systemd);
}

#[test]
fn builtin_recipes_match_the_repository() {
    let builtin = recipe::load(&recipe::Source::Builtin).unwrap();
    let on_disk = recipe::load_dir(&recipes_dir()).unwrap();
    let ids = |rs: &[recipe::Recipe]| rs.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&builtin), ids(&on_disk));
    assert!(
        recipe::validate(&recipe::Source::Builtin)
            .unwrap()
            .is_empty()
    );
}
