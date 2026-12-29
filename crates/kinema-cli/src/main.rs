use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

mod commands;
mod doc;

use commands::check::Stage;
use commands::CommandResult;

#[derive(Parser)]
#[command(
    name = "kinema",
    version,
    about = "Circuit Description Language & KiCad Equivalence Verification Tool",
    after_help = "Learn more:\n  Run 'kinema guide' to browse design workflows, schematic SVG generation, rules, and sync.\n  Run 'kinema guide --search \"<task>\"' to search topics by task or command name.\n  Run 'kinema explain <CODE>' for diagnostic remediation.\n  Run 'kinema mcp' to launch as an MCP server for AI coding agents."
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Clone, Debug)]
pub enum Commands {
    /// Format kinema source files into canonical form (modifies files in-place unless --check is specified)
    Fmt {
        #[arg(long)]
        check: bool,
        #[arg(default_value = "")]
        files: Vec<String>,
    },
    /// Check syntax, static lint rules, board equivalence, and DRC
    Check {
        #[arg(long)]
        stage: Option<Stage>,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        deny_warnings: bool,
        #[arg(long, alias = "signoff")]
        strict: bool,
        /// Explicit path to KiCad configuration directory containing fp-lib-table and kicad_common.json
        #[arg(long)]
        kicad_config_dir: Option<PathBuf>,
        /// Explicit path to KiCad footprint library directory
        #[arg(long, alias = "footprint-dir")]
        kicad_footprint_dir: Option<PathBuf>,
        /// Explicit path to fp-lib-table file
        #[arg(long)]
        fp_lib_table: Option<PathBuf>,
        /// Additional search directories for footprint libraries
        #[arg(short = 'I', long = "search-path")]
        search_paths: Vec<PathBuf>,
        #[arg(default_value = "")]
        files: Vec<String>,
    },
    /// Generate flat netlist IR
    Ir {
        #[arg(long, default_value_t = true)]
        json: bool,
        #[arg(default_value = "")]
        files: Vec<String>,
    },
    /// Generate KiCad .net netlist (writes to file if -o/--output is specified)
    Netlist {
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(default_value = "")]
        files: Vec<String>,
    },
    /// Generate .kicad_pro netclass config and .kicad_dru custom rules (writes files to disk)
    Rules {
        #[arg(short, long)]
        pro: Option<PathBuf>,
        #[arg(short, long)]
        dru: Option<PathBuf>,
        #[arg(default_value = "")]
        files: Vec<String>,
    },
    /// Generate schematic diagram JSON (Yosys-compatible; render to SVG with external netlistsvg)
    Graph {
        #[arg(long, default_value_t = true)]
        json: bool,
        /// Emit a single flattened netlist instead of preserving module hierarchy
        #[arg(long)]
        flat: bool,
        /// Render only a specific module by name
        #[arg(short, long)]
        module: Option<String>,
        /// Write one <module>.json file per non-leaf module into this directory
        #[arg(short, long)]
        out_dir: Option<PathBuf>,
        /// Keep power and ground nets as continuous wires instead of per-pin symbols
        #[arg(long)]
        no_power_symbols: bool,
        #[arg(default_value = "")]
        files: Vec<String>,
    },
    /// Synchronize a KiCad PCB board file headlessly from the elaborated circuit design
    Sync {
        /// Explicit path to target .kicad_pcb file (defaults to configured board in kinema.toml)
        #[arg(short, long)]
        board: Option<PathBuf>,
        /// Preview additions, replacements, updates, removals, and stale connections without writing
        #[arg(long, alias = "preview")]
        dry_run: bool,
        /// Output sync plan and diagnostics as JSON
        #[arg(long)]
        json: bool,
        /// Explicit path to KiCad configuration directory containing fp-lib-table and kicad_common.json
        #[arg(long)]
        kicad_config_dir: Option<PathBuf>,
        /// Explicit path to KiCad footprint library directory
        #[arg(long, alias = "footprint-dir")]
        kicad_footprint_dir: Option<PathBuf>,
        /// Explicit path to fp-lib-table file
        #[arg(long)]
        fp_lib_table: Option<PathBuf>,
        /// Additional search directories for footprint libraries
        #[arg(short = 'I', long = "search-path")]
        search_paths: Vec<PathBuf>,
        #[arg(default_value = "")]
        files: Vec<String>,
    },
    /// Draft leaf module template from symbol name or component name
    GenLeaf {
        name: String,
        #[arg(short, long)]
        prefix: Option<String>,
        #[arg(short, long)]
        footprint: Option<String>,
    },
    /// View guides, best practices, documentation topic index, or search by task/command
    Guide {
        /// Topic ID, alias, or task/command search phrase (e.g. 'identity', 'schematic', 'generate schematic'). If omitted, prints topic index.
        topic: Vec<String>,
        /// Search documentation topics by task phrase or command name and return ranked matches
        #[arg(short, long)]
        search: bool,
        /// Output formatted as JSON
        #[arg(long)]
        json: bool,
        /// Output clean plain text without terminal formatting
        #[arg(long)]
        plain: bool,
    },
    /// Explain a diagnostic rule code or error in detail
    Explain {
        /// Diagnostic rule code to explain (e.g. 'identity-missing', 'decouple-missing')
        code: String,
        /// Output formatted as JSON
        #[arg(long)]
        json: bool,
        /// Output clean plain text without terminal formatting
        #[arg(long)]
        plain: bool,
    },
    /// Start Model Context Protocol (MCP) server over stdio
    Mcp,
}

fn execute_command(command: Commands, default_mode: Option<agent_man::RenderMode>) -> CommandResult {
    match command {
        Commands::Fmt { check, files } => commands::fmt::run_fmt(&files, check),
        Commands::Check {
            stage,
            json,
            deny_warnings,
            strict,
            kicad_config_dir,
            kicad_footprint_dir,
            fp_lib_table,
            search_paths,
            files,
        } => {
            let mode = if json {
                agent_man::RenderMode::Json
            } else if let Some(m) = default_mode {
                m
            } else if !std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                agent_man::RenderMode::Agent
            } else {
                agent_man::RenderMode::Terminal
            };
            let args = commands::check::CheckArgs {
                stage,
                json,
                mode: Some(mode),
                deny_warnings,
                strict,
                kicad_config_dir,
                kicad_footprint_dir,
                fp_lib_table,
                search_paths,
                files,
            };
            commands::check::run_check(&args)
        }
        Commands::Ir { json, files } => commands::ir::run_ir(&files, json),
        Commands::Netlist { output, files } => commands::netlist::run_netlist(&files, output),
        Commands::Rules { pro, dru, files } => commands::rules::run_rules(&files, pro, dru),
        Commands::Graph {
            json: _,
            flat,
            module,
            out_dir,
            no_power_symbols,
            files,
        } => commands::graph::run_graph(
            &files,
            commands::graph::GraphOptions {
                flat,
                module,
                out_dir,
                power_symbols: !no_power_symbols,
            },
        ),
        Commands::Sync {
            board,
            dry_run,
            json,
            kicad_config_dir,
            kicad_footprint_dir,
            fp_lib_table,
            search_paths,
            files,
        } => {
            let args = commands::sync::SyncArgs {
                board,
                dry_run,
                json,
                kicad_config_dir,
                kicad_footprint_dir,
                fp_lib_table,
                search_paths,
                files,
            };
            commands::sync::run_sync(&args)
        }
        Commands::GenLeaf {
            name,
            prefix,
            footprint,
        } => commands::gen_leaf::run_gen_leaf(&name, prefix.as_deref(), footprint.as_deref()),
        Commands::Guide {
            topic,
            search,
            json,
            plain,
        } => {
            let doc_engine = doc::build_doc_engine();
            let mode = if json {
                agent_man::RenderMode::Json
            } else if plain || !std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                agent_man::RenderMode::Agent
            } else {
                agent_man::RenderMode::Terminal
            };

            let joined = topic.join(" ");
            let query = joined.trim();

            if search {
                if query.is_empty() {
                    if json {
                        let data = doc::render_topic_index_json(&doc_engine);
                        let out = format!(
                            "{}\n",
                            serde_json::to_string_pretty(&data).unwrap_or_default()
                        );
                        return CommandResult {
                            stdout: out,
                            stderr: String::new(),
                            success: true,
                            data: Some(data),
                        };
                    }
                    return match doc_engine.guide(None, mode) {
                        Ok(content) => CommandResult::success(content),
                        Err(e) => CommandResult::error(format!("{}\n", e)),
                    };
                }

                let matches = doc::search_topics(&doc_engine, query, 5);
                if json {
                    let payload = serde_json::json!({
                        "query": query,
                        "matches": matches,
                    });
                    let out = format!(
                        "{}\n",
                        serde_json::to_string_pretty(&payload).unwrap_or_default()
                    );
                    return CommandResult {
                        stdout: out,
                        stderr: String::new(),
                        success: true,
                        data: Some(payload),
                    };
                }
                let text = doc::render_suggestions_text(query, &matches, false, mode);
                return CommandResult::success(text);
            }

            if query.is_empty() {
                if json {
                    let data = doc::render_topic_index_json(&doc_engine);
                    let out = format!(
                        "{}\n",
                        serde_json::to_string_pretty(&data).unwrap_or_default()
                    );
                    return CommandResult {
                        stdout: out,
                        stderr: String::new(),
                        success: true,
                        data: Some(data),
                    };
                }
                return match doc_engine.guide(None, mode) {
                    Ok(content) => CommandResult::success(content),
                    Err(e) => CommandResult::error(format!("{}\n", e)),
                };
            }

            // 1. Keep exact topic / alias matches stable
            if let Some(page) = doc_engine.lookup_exact(query) {
                return match doc_engine.guide(Some(&page.id), mode) {
                    Ok(content) => CommandResult::success(content),
                    Err(e) => CommandResult::error(format!("{}\n", e)),
                };
            }

            // 2. Unknown topic: return ranked suggestions (machine-readable in --json mode)
            let suggestions = doc::search_topics(&doc_engine, query, 5);
            if json {
                let payload = serde_json::json!({
                    "found": false,
                    "query": query,
                    "suggestions": suggestions,
                });
                let out = format!(
                    "{}\n",
                    serde_json::to_string_pretty(&payload).unwrap_or_default()
                );
                return CommandResult {
                    stdout: out,
                    stderr: String::new(),
                    success: false,
                    data: Some(payload),
                };
            }
            let text = doc::render_suggestions_text(query, &suggestions, true, mode);
            CommandResult::error(text)
        }
        Commands::Explain { code, json, plain } => {
            let doc_engine = doc::build_doc_engine();
            let mode = if json {
                agent_man::RenderMode::Json
            } else if plain || !std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                agent_man::RenderMode::Agent
            } else {
                agent_man::RenderMode::Terminal
            };

            match doc_engine.explain(&code, mode) {
                Ok(content) => CommandResult::success(content),
                Err(e) => CommandResult::error(format!("{}\n", e)),
            }
        }
        Commands::Mcp => {
            // Handled separately in main
            unreachable!("Mcp subcommand is handled directly in main")
        }
    }
}

fn run_mcp() -> ExitCode {
    let mut engine = doc::build_doc_engine();
    let cmd = Cli::command();

    if let Err(e) = engine.register_clap_tools(cmd, &["guide", "explain", "mcp"], |_name, matches| {
        let res = match Cli::from_arg_matches(&matches) {
            Ok(cli) => execute_command(cli.command, Some(agent_man::RenderMode::Mcp)),
            Err(e) => commands::CommandResult::error(e.to_string()),
        };

        res.to_tool_result().into()
    }) {
        eprintln!("Error registering MCP tools: {}", e);
        return ExitCode::from(1);
    }

    for tool in &mut engine.tools {
        match tool.name.as_str() {
            "check" => tool.see_page = Some("workflow".into()),
            "fmt" => tool.see_page = Some("syntax".into()),
            "ir" => tool.see_page = Some("syntax".into()),
            "netlist" => tool.see_page = Some("workflow".into()),
            "rules" => tool.see_page = Some("constraints".into()),
            "graph" => tool.see_page = Some("schematic".into()),
            "sync" => tool.see_page = Some("workflow".into()),
            "gen-leaf" => tool.see_page = Some("syntax".into()),
            _ => {}
        }
    }

    if let Err(e) = engine.serve_stdio() {
        eprintln!("Error running MCP server: {}", e);
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    if matches!(cli.command, Commands::Mcp) {
        return run_mcp();
    }

    let result = execute_command(cli.command, None);
    result.print();
    result.exit_code()
}
