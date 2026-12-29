use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("Failed to read project file '{0}': {1}")]
    Io(PathBuf, std::io::Error),
    #[error("Failed to parse TOML in '{0}': {1}")]
    Toml(PathBuf, Box<toml::de::Error>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSection {
    pub name: Option<String>,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub libraries: Vec<String>,
    pub board: Option<String>,
}

impl Default for ProjectSection {
    fn default() -> Self {
        Self {
            name: Some("kinema_project".into()),
            sources: vec!["src/*.v".into()],
            libraries: vec!["lib/*.v".into()],
            board: Some("board.kicad_pcb".into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct KicadSection {
    pub config_dir: Option<PathBuf>,
    pub footprint_dir: Option<PathBuf>,
    pub fp_lib_table: Option<PathBuf>,
    #[serde(default)]
    pub search_paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NetclassConfig {
    pub clearance: Option<String>,
    pub track_width: Option<String>,
    pub via_diameter: Option<String>,
    pub via_drill: Option<String>,
    pub diff_pair_width: Option<String>,
    pub diff_pair_gap: Option<String>,
}

pub type DefaultNetclassConfig = NetclassConfig;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LengthRuleConfig {
    pub netclass: Option<String>,
    #[serde(default)]
    pub nets: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    pub min: Option<String>,
    pub max: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SkewRuleConfig {
    pub netclass: Option<String>,
    #[serde(default)]
    pub nets: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    pub max: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DiffPairRuleConfig {
    pub pair: Option<String>,
    #[serde(default)]
    pub pairs: Vec<String>,
    pub min_width: Option<String>,
    pub max_width: Option<String>,
    pub min_gap: Option<String>,
    pub max_gap: Option<String>,
    pub max_skew: Option<String>,
    pub pad_escape: Option<String>,
    pub max_uncoupled: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RulesSection {
    pub preset: Option<String>,
    #[serde(default)]
    pub default: Option<NetclassConfig>,
    pub min_clearance: Option<String>,
    pub min_track_width: Option<String>,
    pub min_via_diameter: Option<String>,
    pub min_via_drill: Option<String>,
    pub min_hole_to_hole: Option<String>,
    pub min_copper_edge_clearance: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub length: BTreeMap<String, LengthRuleConfig>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skew: BTreeMap<String, SkewRuleConfig>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub diffpair: BTreeMap<String, DiffPairRuleConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct ProjectConfig {
    pub project: ProjectSection,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kicad: Option<KicadSection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules: Option<RulesSection>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub netclass: BTreeMap<String, NetclassConfig>,
}

#[derive(Deserialize)]
struct RawProjectConfig {
    #[serde(default)]
    project: Option<ProjectSection>,
    #[serde(default)]
    kicad: Option<KicadSection>,
    #[serde(default)]
    rules: Option<RulesSection>,
    #[serde(default)]
    netclass: BTreeMap<String, NetclassConfig>,
    name: Option<String>,
    #[serde(default)]
    sources: Option<Vec<String>>,
    #[serde(default)]
    libraries: Option<Vec<String>>,
    board: Option<String>,
}

impl<'de> Deserialize<'de> for ProjectConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = RawProjectConfig::deserialize(deserializer)?;
        let default = ProjectSection::default();
        let project = match raw.project {
            Some(mut sec) => {
                if sec.name.is_none() {
                    sec.name = raw.name.or(default.name);
                }
                if sec.board.is_none() {
                    sec.board = raw.board.or(default.board);
                }
                sec
            }
            None => ProjectSection {
                name: raw.name.or(default.name),
                sources: raw.sources.unwrap_or(default.sources),
                libraries: raw.libraries.unwrap_or(default.libraries),
                board: raw.board.or(default.board),
            },
        };
        Ok(ProjectConfig {
            project,
            kicad: raw.kicad,
            rules: raw.rules,
            netclass: raw.netclass,
        })
    }
}

impl ProjectConfig {
    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Self, ProjectError> {
        let path = path.as_ref();
        let content = std::fs::read_to_string(path)
            .map_err(|e| ProjectError::Io(path.to_path_buf(), e))?;
        toml::from_str(&content)
            .map_err(|e| ProjectError::Toml(path.to_path_buf(), Box::new(e)))
    }

    pub fn load_or_default(path: impl AsRef<Path>) -> Self {
        Self::load_from_file(path).unwrap_or_default()
    }
}
