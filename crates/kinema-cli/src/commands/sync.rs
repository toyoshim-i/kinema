use super::common::{
    format_report, load_source_files, resolve_project_sources_with_diagnostics,
};
use super::CommandResult;
use kinema_elab::elaborate_sources;
use kinema_kicad::footprint::{FootprintResolver, FootprintResolverOptions};
use kinema_kicad::{format_sync_plan_text, sync_board};
use kinema_lint::diagnostic::LintReport;
use kinema_syntax::project::ProjectConfig;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct SyncArgs {
    pub board: Option<PathBuf>,
    pub dry_run: bool,
    pub json: bool,
    pub kicad_config_dir: Option<PathBuf>,
    pub kicad_footprint_dir: Option<PathBuf>,
    pub fp_lib_table: Option<PathBuf>,
    pub search_paths: Vec<PathBuf>,
    pub files: Vec<String>,
}

pub fn run_sync(args: &SyncArgs) -> CommandResult {
    let (paths, resolved_board_path, config_diags) =
        resolve_project_sources_with_diagnostics(&args.files, false);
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

    let target_board = args
        .board
        .clone()
        .or(resolved_board_path)
        .or_else(|| config.project.board.as_ref().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("board.kicad_pcb"));

    let ir = match elaborate_sources(&source_files) {
        Ok(ir) => ir,
        Err(e) => return CommandResult::error(format!("Elaboration error: {}\n", e)),
    };

    let effective_fp_table = args
        .fp_lib_table
        .clone()
        .or_else(|| config.kicad.as_ref().and_then(|k| k.fp_lib_table.clone()));

    let effective_config_dir = args
        .kicad_config_dir
        .clone()
        .or_else(|| std::env::var("KICAD_CONFIG_DIR").ok().map(PathBuf::from))
        .or_else(|| config.kicad.as_ref().and_then(|k| k.config_dir.clone()));

    let effective_footprint_dir = args
        .kicad_footprint_dir
        .clone()
        .or_else(|| std::env::var("KICAD_FOOTPRINT_DIR").ok().map(PathBuf::from))
        .or_else(|| config.kicad.as_ref().and_then(|k| k.footprint_dir.clone()));

    let mut effective_search_paths = args.search_paths.clone();
    if let Some(kicad_sec) = &config.kicad {
        for sp in &kicad_sec.search_paths {
            if !effective_search_paths.contains(sp) {
                effective_search_paths.push(sp.clone());
            }
        }
    }

    // Prefer board directory if it hosts a project fp-lib-table, else current directory / source directory
    let board_dir = target_board
        .parent()
        .filter(|p| !p.as_os_str().is_empty());
    let source_dir = paths
        .first()
        .and_then(|p| p.parent())
        .filter(|p| !p.as_os_str().is_empty());

    let project_dir = if let Some(bd) = board_dir {
        if bd.join("fp-lib-table").exists() {
            bd
        } else if Path::new("fp-lib-table").exists() {
            Path::new(".")
        } else {
            source_dir.unwrap_or(bd)
        }
    } else if Path::new("fp-lib-table").exists() {
        Path::new(".")
    } else {
        source_dir.unwrap_or(Path::new("."))
    };

    if let Some(bd) = board_dir {
        let bd_buf = bd.to_path_buf();
        if !effective_search_paths.contains(&bd_buf) {
            effective_search_paths.push(bd_buf);
        }
    }
    let cwd_buf = PathBuf::from(".");
    if !effective_search_paths.contains(&cwd_buf) {
        effective_search_paths.push(cwd_buf);
    }

    let resolver_opts = FootprintResolverOptions {
        fp_lib_table: effective_fp_table,
        kicad_config_dir: effective_config_dir,
        kicad_config_home: None,
        kicad_footprint_dir: effective_footprint_dir,
        search_dirs: effective_search_paths,
    };
    let resolver = FootprintResolver::auto_discover_with_options(project_dir, &resolver_opts);

    let existing_content = if target_board.exists() {
        match fs::read_to_string(&target_board) {
            Ok(c) => Some(c),
            Err(e) => {
                return CommandResult::error(format!(
                    "Failed to read board file '{}': {}\n",
                    target_board.display(),
                    e
                ));
            }
        }
    } else {
        None
    };

    let output = sync_board(
        &ir,
        existing_content.as_deref(),
        &target_board.display().to_string(),
        &resolver,
        args.dry_run,
    );

    if output.plan.ok() && !args.dry_run {
        if let Some(new_content) = &output.board_content {
            if let Some(parent) = target_board.parent().filter(|p| !p.as_os_str().is_empty()) {
                if let Err(e) = fs::create_dir_all(parent) {
                    return CommandResult::error(format!(
                        "Failed to create directory '{}': {}\n",
                        parent.display(),
                        e
                    ));
                }
            }
            if let Err(e) = fs::write(&target_board, new_content) {
                return CommandResult::error(format!(
                    "Failed to write board file '{}': {}\n",
                    target_board.display(),
                    e
                ));
            }
        }
    }

    let data = serde_json::to_value(&output.plan).ok();
    let rendered = if args.json {
        format!(
            "{}\n",
            serde_json::to_string_pretty(&output.plan).unwrap_or_default()
        )
    } else {
        format_sync_plan_text(&output.plan)
    };

    CommandResult {
        stdout: rendered,
        stderr: String::new(),
        success: output.plan.ok(),
        data,
    }
}
