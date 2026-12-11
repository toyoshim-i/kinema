use kinema_lint::codes;
use kinema_lint::diagnostic::{Diagnostic, LintReport, Subject};
use kinema_syntax::ast::{SourceFile, SourceLocation};
use kinema_syntax::parser::parse;
use kinema_syntax::project::ProjectConfig;
use std::fs;
use std::path::{Path, PathBuf};

pub fn resolve_project_sources(specified_files: &[String]) -> (Vec<PathBuf>, Option<PathBuf>) {
    let (paths, board_path, _) = resolve_project_sources_with_diagnostics(specified_files, false);
    (paths, board_path)
}

pub fn resolve_project_sources_with_diagnostics(
    specified_files: &[String],
    include_project_sources_with_files: bool,
) -> (Vec<PathBuf>, Option<PathBuf>, Vec<Diagnostic>) {
    let mut paths = Vec::new();
    let mut board_path = None;
    let mut diags = Vec::new();

    let has_config = Path::new("kinema.toml").exists();
    let config_text = if has_config {
        fs::read_to_string("kinema.toml").ok()
    } else {
        None
    };
    let config = if has_config {
        ProjectConfig::load_or_default("kinema.toml")
    } else {
        ProjectConfig::default()
    };

    if !specified_files.is_empty() && specified_files.iter().any(|f| !f.is_empty()) {
        for f in specified_files {
            if !f.is_empty() {
                let p = PathBuf::from(f);
                if p.extension().is_some_and(|ext| ext == "kicad_pcb") {
                    board_path = Some(p);
                } else {
                    paths.push(p);
                }
            }
        }
        let mut seen: std::collections::HashSet<PathBuf> = paths
            .iter()
            .map(|p| p.canonicalize().unwrap_or_else(|_| p.clone()))
            .collect();
        if has_config {
            if include_project_sources_with_files {
                collect_config_patterns(
                    &config.project.sources,
                    "source",
                    config_text.as_deref(),
                    &mut paths,
                    &mut seen,
                    &mut diags,
                );
            }
            collect_config_patterns(
                &config.project.libraries,
                "library",
                config_text.as_deref(),
                &mut paths,
                &mut seen,
                &mut diags,
            );
        }
        // Always include lib/std.v if it exists and not already included
        let std_lib = PathBuf::from("lib/std.v");
        if std_lib.exists() {
            let key = std_lib.canonicalize().unwrap_or_else(|_| std_lib.clone());
            if seen.insert(key) {
                paths.insert(0, std_lib);
            }
        }
    } else {
        let mut seen = std::collections::HashSet::new();
        // Collect from kinema.toml
        if has_config {
            collect_config_patterns(
                &config.project.sources,
                "source",
                config_text.as_deref(),
                &mut paths,
                &mut seen,
                &mut diags,
            );
            collect_config_patterns(
                &config.project.libraries,
                "library",
                config_text.as_deref(),
                &mut paths,
                &mut seen,
                &mut diags,
            );
        } else {
            for pattern in &config.project.sources {
                if let Ok(entries) = glob::glob(pattern) {
                    for entry in entries.flatten() {
                        let key = entry.canonicalize().unwrap_or_else(|_| entry.clone());
                        if seen.insert(key) {
                            paths.push(entry);
                        }
                    }
                }
            }
            for pattern in &config.project.libraries {
                if let Ok(entries) = glob::glob(pattern) {
                    for entry in entries.flatten() {
                        let key = entry.canonicalize().unwrap_or_else(|_| entry.clone());
                        if seen.insert(key) {
                            paths.push(entry);
                        }
                    }
                }
            }
        }
        if let Some(b) = &config.project.board {
            board_path = Some(PathBuf::from(b));
        }
    }

    (paths, board_path, diags)
}

fn is_glob_pattern(pattern: &str) -> bool {
    pattern.contains('*') || pattern.contains('?') || pattern.contains('[')
}

fn find_pattern_line(config_text: Option<&str>, pattern: &str) -> usize {
    if let Some(text) = config_text {
        let quoted = format!("\"{}\"", pattern);
        for (idx, line) in text.lines().enumerate() {
            if line.contains(&quoted) || line.contains(pattern) {
                return idx + 1;
            }
        }
    }
    1
}

fn collect_config_patterns(
    patterns: &[String],
    kind: &str,
    config_text: Option<&str>,
    paths: &mut Vec<PathBuf>,
    seen: &mut std::collections::HashSet<PathBuf>,
    diags: &mut Vec<Diagnostic>,
) {
    for pattern in patterns {
        let line = find_pattern_line(config_text, pattern);
        if is_glob_pattern(pattern) {
            match glob::glob(pattern) {
                Ok(entries) => {
                    let mut matched = 0usize;
                    for entry in entries.flatten() {
                        matched += 1;
                        let key = entry.canonicalize().unwrap_or_else(|_| entry.clone());
                        if seen.insert(key) {
                            paths.push(entry);
                        }
                    }
                    if matched == 0 {
                        diags.push(Diagnostic {
                            stage: "lint".into(),
                            code: codes::IO_ERROR.into(),
                            severity: "warning".into(),
                            location: Some(SourceLocation {
                                file: "kinema.toml".into(),
                                line,
                                col: 1,
                            }),
                            subject: Subject {
                                kind: "file".into(),
                                name: Some(pattern.clone()),
                                path: None,
                                id: None,
                                ref_des: None,
                                pad: None,
                            },
                            related: vec![],
                            expected: None,
                            actual: None,
                            fix: None,
                            message: format!(
                                "Configured {} glob '{}' in kinema.toml matched no files",
                                kind, pattern
                            ),
                        });
                    }
                }
                Err(e) => {
                    diags.push(Diagnostic {
                        stage: "parse".into(),
                        code: codes::IO_ERROR.into(),
                        severity: "error".into(),
                        location: Some(SourceLocation {
                            file: "kinema.toml".into(),
                            line,
                            col: 1,
                        }),
                        subject: Subject {
                            kind: "file".into(),
                            name: Some(pattern.clone()),
                            path: None,
                            id: None,
                            ref_des: None,
                            pad: None,
                        },
                        related: vec![],
                        expected: None,
                        actual: None,
                        fix: None,
                        message: format!(
                            "Invalid {} glob '{}' in kinema.toml: {}",
                            kind, pattern, e
                        ),
                    });
                }
            }
        } else {
            let p = PathBuf::from(pattern);
            if p.exists() {
                let key = p.canonicalize().unwrap_or_else(|_| p.clone());
                if seen.insert(key) {
                    paths.push(p);
                }
            } else {
                diags.push(Diagnostic {
                    stage: "parse".into(),
                    code: codes::IO_ERROR.into(),
                    severity: "error".into(),
                    location: Some(SourceLocation {
                        file: "kinema.toml".into(),
                        line,
                        col: 1,
                    }),
                    subject: Subject {
                        kind: "file".into(),
                        name: Some(pattern.clone()),
                        path: None,
                        id: None,
                        ref_des: None,
                        pad: None,
                    },
                    related: vec![],
                    expected: None,
                    actual: None,
                    fix: None,
                    message: format!(
                        "Configured {} path '{}' in kinema.toml does not exist",
                        kind, pattern
                    ),
                });
            }
        }
    }
}

pub fn load_source_files(paths: &[PathBuf]) -> Result<Vec<SourceFile>, LintReport> {
    let mut files = Vec::new();
    let mut diags = Vec::new();

    for path in paths {
        let content = match fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                diags.push(Diagnostic {
                    stage: "parse".into(),
                    code: codes::IO_ERROR.into(),
                    severity: "error".into(),
                    location: Some(SourceLocation {
                        file: path.display().to_string(),
                        line: 1,
                        col: 1,
                    }),
                    subject: Subject {
                        kind: "file".into(),
                        name: Some(path.display().to_string()),
                        path: None,
                        id: None,
                        ref_des: None,
                        pad: None,
                    },
                    related: vec![],
                    expected: None,
                    actual: None,
                    fix: None,
                    message: format!("Failed to read file: {}", e),
                });
                continue;
            }
        };

        match parse(&path.display().to_string(), &content) {
            Ok(ast) => files.push(ast),
            Err(e) => {
                diags.push(Diagnostic {
                    stage: "parse".into(),
                    code: codes::SYNTAX_ERROR.into(),
                    severity: "error".into(),
                    location: Some(SourceLocation {
                        file: e.file,
                        line: e.line,
                        col: e.col,
                    }),
                    subject: Subject {
                        kind: "syntax".into(),
                        name: None,
                        path: None,
                        id: None,
                        ref_des: None,
                        pad: None,
                    },
                    related: vec![],
                    expected: None,
                    actual: None,
                    fix: None,
                    message: e.message,
                });
            }
        }
    }

    if !diags.is_empty() {
        Err(LintReport::from_diagnostics(diags))
    } else {
        Ok(files)
    }
}

pub fn format_report(report: &LintReport, mode: agent_man::RenderMode) -> String {
    if mode == agent_man::RenderMode::Json {
        format!("{}\n", serde_json::to_string_pretty(report).unwrap_or_default())
    } else if report.diagnostics.is_empty() {
        "All checks passed (0 errors, 0 warnings).\n".to_string()
    } else {
        let mut out = String::new();
        let doc_engine = crate::doc::build_doc_engine();
        for d in &report.diagnostics {
            let sev = if d.severity == "error" {
                "ERROR"
            } else {
                "WARNING"
            };
            let loc_str = if let Some(loc) = &d.location {
                format!(" [{}:{}]", loc.file, loc.line)
            } else {
                String::new()
            };
            out.push_str(&format!("[{}] {}{}: {}\n", sev, d.code, loc_str, d.message));
            if let Some(f) = &d.fix {
                out.push_str(&format!("  Suggestion: {}\n", f));
            }
            if let Some(hint) = doc_engine.hint(&d.code, mode) {
                out.push_str(&format!("  {}\n", hint));
            }
        }
        out
    }
}
