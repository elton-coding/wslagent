//! Agent recipes: declarative YAML files describing how to install, verify,
//! update and remove an agent inside a WSL distro. See `recipes/README.md`.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

/// Recipe format version understood by this build.
pub const SCHEMA_VERSION: u32 = 1;

/// Package managers a recipe may list dependencies for.
pub const PACKAGE_MANAGERS: &[&str] = &["apt", "dnf", "pacman", "apk", "zypper"];

/// Environment variable that overrides where recipes are loaded from.
pub const RECIPES_DIR_ENV: &str = "WSLAGENT_RECIPES";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecipeStatus {
    Stable,
    Beta,
    Deprecated,
}

impl RecipeStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            RecipeStatus::Stable => "stable",
            RecipeStatus::Beta => "beta",
            RecipeStatus::Deprecated => "deprecated",
        }
    }
}

impl fmt::Display for RecipeStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub category: String,
    pub status: RecipeStatus,
    pub replaced_by: Option<String>,
    pub homepage: String,
    pub docs: String,
    pub source: Option<String>,
    pub summary: Summary,
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub requires: Requires,
    pub install: Install,
    pub bin: String,
    pub path: Option<String>,
    pub verify: String,
    pub doctor: Option<String>,
    pub health: Option<String>,
    pub update: Option<String>,
    #[serde(default)]
    pub uninstall: Vec<String>,
    #[serde(default)]
    pub purge: Vec<String>,
    pub auth: Option<Auth>,
    pub launch: String,
    pub verified_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Summary {
    pub zh: String,
    pub en: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Requires {
    /// Required system packages, keyed by package manager.
    #[serde(default)]
    pub packages: BTreeMap<String, Vec<String>>,
    pub optional_packages: Option<OptionalPackages>,
    /// Runtime version constraints, e.g. `node: ">=22"`.
    #[serde(default)]
    pub runtime: BTreeMap<String, String>,
    /// The agent needs systemd enabled in `/etc/wsl.conf`.
    #[serde(default)]
    pub systemd: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionalPackages {
    pub reason: String,
    #[serde(flatten)]
    pub packages: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Install {
    pub method: String,
    pub steps: Vec<Step>,
    #[serde(default)]
    pub post_install: Vec<Step>,
    #[serde(default)]
    pub alternatives: Vec<Alternative>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub run: String,
    /// Needs a real terminal (login flows, onboarding wizards).
    #[serde(default)]
    pub interactive: bool,
    /// Skip the step when this command exits 0.
    pub check: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alternative {
    pub name: String,
    #[serde(default)]
    pub requires: BTreeMap<String, String>,
    pub run: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Auth {
    pub interactive: Option<String>,
    #[serde(default)]
    pub env: Vec<AuthEnv>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthEnv {
    pub name: String,
    #[serde(default)]
    pub optional: bool,
}

impl Recipe {
    /// Hosts the install steps download from, e.g. `claude.ai`.
    pub fn install_hosts(&self) -> Vec<String> {
        let mut hosts = BTreeSet::new();
        for step in &self.install.steps {
            hosts.extend(https_hosts(&step.run));
        }
        hosts.into_iter().collect()
    }

    pub fn is_listed_by_default(&self) -> bool {
        self.status != RecipeStatus::Deprecated
    }
}

/// Extract the host part of every `https://` URL in a shell command.
fn https_hosts(command: &str) -> Vec<String> {
    command
        .split("https://")
        .skip(1)
        .filter_map(|rest| {
            let host: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
                .collect();
            (!host.is_empty()).then_some(host)
        })
        .collect()
}

#[derive(Debug, thiserror::Error)]
pub enum RecipeError {
    #[error("无法读取 {path}：{source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} 格式错误：{source}")]
    Parse {
        path: PathBuf,
        source: serde_norway::Error,
    },
}

pub fn load_file(path: &Path) -> Result<Recipe, RecipeError> {
    let text = std::fs::read_to_string(path).map_err(|source| RecipeError::Io {
        path: path.to_owned(),
        source,
    })?;
    serde_norway::from_str(&text).map_err(|source| RecipeError::Parse {
        path: path.to_owned(),
        source,
    })
}

fn recipe_files(dir: &Path) -> Result<Vec<PathBuf>, RecipeError> {
    let entries = std::fs::read_dir(dir).map_err(|source| RecipeError::Io {
        path: dir.to_owned(),
        source,
    })?;
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file() && matches!(p.extension().and_then(|e| e.to_str()), Some("yaml" | "yml"))
        })
        .collect();
    files.sort();
    Ok(files)
}

/// Load every recipe in `dir`, sorted by id. Stops at the first broken file;
/// use [`validate_dir`] to get a full report instead.
pub fn load_dir(dir: &Path) -> Result<Vec<Recipe>, RecipeError> {
    let mut recipes = recipe_files(dir)?
        .iter()
        .map(|p| load_file(p))
        .collect::<Result<Vec<_>, _>>()?;
    recipes.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(recipes)
}

/// Locate the recipes directory: explicit path, then `$WSLAGENT_RECIPES`,
/// then `recipes/` next to the executable, then `recipes/` in the current
/// directory or any of its parents.
pub fn find_recipes_dir(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = explicit {
        return Some(dir.to_owned());
    }
    if let Some(dir) = std::env::var_os(RECIPES_DIR_ENV) {
        return Some(PathBuf::from(dir));
    }
    let has_recipes = |dir: &Path| recipe_files(dir).is_ok_and(|f| !f.is_empty());
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned))
    {
        let candidate = exe_dir.join("recipes");
        if has_recipes(&candidate) {
            return Some(candidate);
        }
    }
    let cwd = std::env::current_dir().ok()?;
    cwd.ancestors()
        .map(|dir| dir.join("recipes"))
        .find(|candidate| has_recipes(candidate))
}

/// A problem found by [`validate_dir`].
#[derive(Debug, Clone, Serialize)]
pub struct Issue {
    pub file: String,
    pub message: String,
}

/// Parse and check every recipe in `dir`, collecting all problems.
pub fn validate_dir(dir: &Path) -> Result<Vec<Issue>, RecipeError> {
    let mut issues = Vec::new();
    let mut loaded = Vec::new();
    for path in recipe_files(dir)? {
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match load_file(&path) {
            Ok(recipe) => {
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                for message in check_recipe(&recipe, &stem) {
                    issues.push(Issue {
                        file: file.clone(),
                        message,
                    });
                }
                loaded.push((file, recipe));
            }
            Err(RecipeError::Parse { source, .. }) => issues.push(Issue {
                file,
                message: format!("格式错误：{source}"),
            }),
            Err(e) => return Err(e),
        }
    }

    let ids: BTreeSet<&str> = loaded.iter().map(|(_, r)| r.id.as_str()).collect();
    for (file, recipe) in &loaded {
        if let Some(target) = &recipe.replaced_by
            && !ids.contains(target.as_str())
        {
            issues.push(Issue {
                file: file.clone(),
                message: format!("replaced_by 指向不存在的配方 {target}"),
            });
        }
    }
    Ok(issues)
}

/// Rules that only need a single recipe. `stem` is the file name without extension.
pub fn check_recipe(r: &Recipe, stem: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if r.schema != SCHEMA_VERSION {
        problems.push(format!(
            "schema 为 {}，当前只支持 {SCHEMA_VERSION}",
            r.schema
        ));
    }
    if !is_valid_id(&r.id) {
        problems.push(format!("id {:?} 只能包含小写字母、数字和连字符", r.id));
    }
    if r.id != stem {
        problems.push(format!("id {:?} 必须与文件名 {stem:?} 一致", r.id));
    }
    for (field, value) in [
        ("name", &r.name),
        ("vendor", &r.vendor),
        ("category", &r.category),
        ("summary.zh", &r.summary.zh),
        ("summary.en", &r.summary.en),
        ("bin", &r.bin),
        ("verify", &r.verify),
        ("launch", &r.launch),
    ] {
        if value.trim().is_empty() {
            problems.push(format!("{field} 不能为空"));
        }
    }
    let urls = [
        ("homepage", Some(&r.homepage)),
        ("docs", Some(&r.docs)),
        ("source", r.source.as_ref()),
    ];
    for (field, url) in urls {
        if let Some(url) = url
            && !url.starts_with("https://")
        {
            problems.push(format!("{field} 必须是 https 链接"));
        }
    }
    if r.install.steps.is_empty() {
        problems.push("install.steps 至少需要一个步骤".into());
    }
    let all_steps = r.install.steps.iter().chain(&r.install.post_install);
    for step in all_steps {
        if step.run.trim().is_empty() {
            problems.push("安装步骤的 run 不能为空".into());
        }
        if step.run.contains("http://") {
            problems.push(format!("安装步骤必须使用 https：{}", step.run));
        }
    }
    let package_maps = std::iter::once(&r.requires.packages)
        .chain(r.requires.optional_packages.as_ref().map(|o| &o.packages));
    for map in package_maps {
        for manager in map.keys() {
            if !PACKAGE_MANAGERS.contains(&manager.as_str()) {
                problems.push(format!("未知的包管理器 {manager}"));
            }
        }
    }
    if r.replaced_by.is_some() && r.status != RecipeStatus::Deprecated {
        problems.push("只有 deprecated 状态的配方才能设置 replaced_by".into());
    }
    if !is_iso_date(&r.verified_at) {
        problems.push(format!(
            "verified_at {:?} 必须是 YYYY-MM-DD 格式",
            r.verified_at
        ));
    }
    problems
}

pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
schema: 1
id: demo
name: Demo
vendor: Example
category: coding-agent
status: stable
homepage: https://example.com
docs: https://example.com/docs
summary: { zh: 示例, en: Demo }
install:
  method: script
  steps:
    - run: curl -fsSL https://get.example.com/install.sh | bash
bin: demo
verify: demo --version
launch: demo
verified_at: 2026-12-02
"#;

    fn parse(text: &str) -> Recipe {
        serde_norway::from_str(text).expect("recipe should parse")
    }

    #[test]
    fn minimal_recipe_is_valid() {
        let r = parse(MINIMAL);
        assert!(check_recipe(&r, "demo").is_empty());
        assert_eq!(r.install_hosts(), vec!["get.example.com"]);
    }

    #[test]
    fn unknown_field_is_rejected() {
        let text = MINIMAL.replace("bin: demo", "bin: demo\nbinary: demo");
        assert!(serde_norway::from_str::<Recipe>(&text).is_err());
    }

    #[test]
    fn rule_violations_are_reported() {
        let text = MINIMAL
            .replace("id: demo", "id: Demo_1")
            .replace("https://get.example.com", "http://get.example.com")
            .replace("verified_at: 2026-12-02", "verified_at: yesterday");
        let problems = check_recipe(&parse(&text), "demo");
        assert_eq!(problems.len(), 4, "{problems:#?}");
    }

    #[test]
    fn extracts_hosts_from_commands() {
        let hosts = https_hosts(
            "curl -fsSL --proto '=https' https://openclaw.ai/install.sh | bash && curl https://a-b.example.org",
        );
        assert_eq!(hosts, vec!["openclaw.ai", "a-b.example.org"]);
    }

    #[test]
    fn id_and_date_rules() {
        assert!(is_valid_id("claude-code"));
        assert!(!is_valid_id("claude--code"));
        assert!(!is_valid_id("-x"));
        assert!(is_iso_date("2026-12-02"));
        assert!(!is_iso_date("2026-1-02"));
    }
}
