use super::common::{
    format_report, load_source_files, resolve_project_sources_with_diagnostics,
};
use super::CommandResult;
use kinema_elab::elaborate_sources;
use kinema_kicad::{generate_kicad_dru_with_rules, merge_kicad_pro_with_config};
use kinema_lint::diagnostic::LintReport;
use kinema_syntax::project::ProjectConfig;
use std::fs;
use std::path::{Path, PathBuf};

pub fn run_rules(
    files: &[String],
    pro: Option<PathBuf>,
    dru: Option<PathBuf>,
) -> CommandResult {
    let (paths, board_path, config_diags) = resolve_project_sources_with_diagnostics(files, false);
    if config_diags.iter().any(|d| d.severity == "error") {
        let report = LintReport::from_diagnostics(config_diags);
        let output = format_report(&report, agent_man::RenderMode::Json);
        let data = serde_json::to_value(&report).ok();
        let mut res = CommandResult::error(output);
        res.data = data;
        return res;
    }

    let source_files = match load_source_files(&paths) {
        Ok(f) => f,
        Err(report) => {
            let output = format_report(&report, agent_man::RenderMode::Json);
            let data = serde_json::to_value(&report).ok();
            let mut res = CommandResult::error(output);
            res.data = data;
            return res;
        }
    };

    let config = if Path::new("kinema.toml").exists() {
        ProjectConfig::load_or_default("kinema.toml")
    } else {
        ProjectConfig::default()
    };

    match elaborate_sources(&source_files) {
        Ok(ir) => {
            let pro_target = if let Some(p) = pro {
                p
            } else if let Some(bp) = board_path {
                bp.with_extension("kicad_pro")
            } else {
                PathBuf::from("board.kicad_pro")
            };

            let dru_target = if let Some(d) = dru {
                d
            } else {
                pro_target.with_extension("kicad_dru")
            };

            if let Some(parent) = pro_target.parent().filter(|p| !p.as_os_str().is_empty()) {
                if let Err(e) = fs::create_dir_all(parent) {
                    return CommandResult::error(format!(
                        "Failed to create directory {}: {}\n",
                        parent.display(),
                        e
                    ));
                }
            }

            let existing_pro_content = fs::read_to_string(&pro_target).ok();
            let pro_content = match merge_kicad_pro_with_config(
                &ir,
                existing_pro_content.as_deref(),
                config.rules.as_ref(),
                &config.netclass,
            ) {
                Ok(c) => c,
                Err(e) => {
                    return CommandResult::error(format!(
                        "Failed to merge project file {}: {}\n",
                        pro_target.display(),
                        e
                    ));
                }
            };
            let dru_content = match generate_kicad_dru_with_rules(&ir, config.rules.as_ref()) {
                Ok(c) => c,
                Err(errs) => {
                    let msg = errs
                        .into_iter()
                        .map(|e| format!("  - {}", e))
                        .collect::<Vec<_>>()
                        .join("\n");
                    return CommandResult::error(format!(
                        "Invalid rule definitions in kinema.toml:\n{}\n",
                        msg
                    ));
                }
            };

            if let Err(e) = fs::write(&pro_target, pro_content) {
                return CommandResult::error(format!(
                    "Failed to write {}: {}\n",
                    pro_target.display(),
                    e
                ));
            }
            if let Err(e) = fs::write(&dru_target, dru_content) {
                return CommandResult::error(format!(
                    "Failed to write {}: {}\n",
                    dru_target.display(),
                    e
                ));
            }

            CommandResult::success(format!(
                "Generated rules:\n  {}\n  {}\n",
                pro_target.display(),
                dru_target.display()
            ))
        }
        Err(e) => CommandResult::error(format!("Elaboration error: {}\n", e)),
    }
}
