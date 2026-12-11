use std::path::Path;
use std::process::Command;

fn get_workspace_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../"))
}

fn kinema_cmd() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kinema"));
    cmd.current_dir(get_workspace_root());
    let empty_dir = get_workspace_root().join("target/empty_kicad_config");
    let _ = std::fs::create_dir_all(&empty_dir);
    cmd.env("KICAD_CONFIG_HOME", &empty_dir)
        .env_remove("KICAD_CONFIG_DIR")
        .env_remove("KICAD_FOOTPRINT_DIR")
        .env_remove("KISYSMOD")
        .env_remove("KICAD10_FOOTPRINT_DIR")
        .env_remove("KICAD9_FOOTPRINT_DIR")
        .env_remove("KICAD8_FOOTPRINT_DIR")
        .env_remove("KICAD7_FOOTPRINT_DIR")
        .env_remove("KICAD6_FOOTPRINT_DIR");
    cmd
}

#[test]
fn test_cli_fmt_check() {
    let output = kinema_cmd()
        .args(["fmt", "examples/timer_core.v", "--check"])
        .output()
        .expect("failed to execute kinema fmt");
    assert!(output.status.success(), "kinema fmt --check must exit 0: {:?}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn test_cli_check_lint_json() {
    let output = kinema_cmd()
        .args(["check", "--stage", "lint", "--json", "examples/timer_core.v"])
        .output()
        .expect("failed to execute kinema check");
    assert!(output.status.success(), "kinema check must exit 0: {:?}", String::from_utf8_lossy(&output.stderr));
    
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["ok"], true);
}

#[test]
fn test_cli_check_stage_fmt_clean() {
    let output = kinema_cmd()
        .args(["check", "--stage", "fmt", "--json", "examples/timer_core.v"])
        .output()
        .expect("failed to execute kinema check");
    assert!(output.status.success(), "kinema check --stage fmt on clean file must exit 0: {:?}", String::from_utf8_lossy(&output.stderr));
    
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["ok"], true);
}

#[test]
fn test_cli_check_stage_fmt_unformatted() {
    let unformatted_path = get_workspace_root().join("target/unformatted_test.v");
    std::fs::write(&unformatted_path, "module  bad_indent  () ;\nendmodule\n").unwrap();

    let output = kinema_cmd()
        .args(["check", "--stage", "fmt", "--json", "target/unformatted_test.v"])
        .output()
        .expect("failed to execute kinema check");
    assert!(!output.status.success(), "kinema check --stage fmt on unformatted file must exit non-zero");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["ok"], false);
    let diags = parsed["diagnostics"].as_array().unwrap();
    assert!(diags.iter().any(|d| d["stage"] == "fmt" && d["code"] == "not-formatted"));

    let _ = std::fs::remove_file(unformatted_path);
}

#[test]
fn test_cli_check_stage_drc_missing_board() {
    let output = kinema_cmd()
        .args(["check", "--stage", "drc", "--json", "non_existent_board.kicad_pcb"])
        .output()
        .expect("failed to execute kinema check");
    assert!(!output.status.success(), "kinema check --stage drc on non-existent board must exit non-zero");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["ok"], false);
    let diags = parsed["diagnostics"].as_array().unwrap();
    assert!(diags.iter().any(|d| d["stage"] == "drc" && d["code"] == "board-missing"));
}

#[test]
fn test_cli_netlist_export() {
    let out_path = "target/cli_test_timer.net";
    let output = kinema_cmd()
        .args(["netlist", "-o", out_path, "examples/timer_core.v"])
        .output()
        .expect("failed to execute kinema netlist");
    assert!(output.status.success(), "kinema netlist must exit 0: {:?}", String::from_utf8_lossy(&output.stderr));

    let abs_out = get_workspace_root().join(out_path);
    let content = std::fs::read_to_string(abs_out).expect("read generated netlist");
    assert!(content.contains("(export (version \"E\")"));
    assert!(content.contains("(comp (ref \"U1\")"));
    assert!(content.contains("(net (code \""));
}

#[test]
fn test_cli_ir_json() {
    let output = kinema_cmd()
        .args(["ir", "--json", "examples/timer_core.v"])
        .output()
        .expect("failed to execute kinema ir");
    assert!(output.status.success(), "kinema ir must exit 0: {:?}", String::from_utf8_lossy(&output.stderr));
    
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["top_module"], "timer_core");
    assert_eq!(parsed["components"].as_array().unwrap().len(), 3);
}

#[test]
fn test_cli_rules() {
    let temp_dir = std::env::temp_dir();
    let pro_file = temp_dir.join("test_rules.kicad_pro");
    let dru_file = temp_dir.join("test_rules.kicad_dru");
    let output = kinema_cmd()
        .args([
            "rules",
            "--pro",
            pro_file.to_str().unwrap(),
            "--dru",
            dru_file.to_str().unwrap(),
            "examples/timer_core.v",
        ])
        .output()
        .expect("failed to execute kinema rules");
    assert!(output.status.success(), "kinema rules must exit 0: {:?}", String::from_utf8_lossy(&output.stderr));
    let _ = std::fs::remove_file(pro_file);
    let _ = std::fs::remove_file(dru_file);
}

#[test]
fn test_cli_graph() {
    // 1. Default mode: power/ground nets are split into per-pin power symbols
    let output = kinema_cmd()
        .args(["graph", "examples/timer_core.v"])
        .output()
        .expect("failed to execute kinema graph");
    assert!(output.status.success(), "kinema graph must exit 0: {:?}", String::from_utf8_lossy(&output.stderr));

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["creator"], "kinema");

    let top = &parsed["modules"]["timer_core"];
    let cells = top["cells"].as_object().expect("cells must be object");

    // Verify all port_directions are strictly "input" or "output" for netlistsvg compatibility
    for (cell_name, cell) in cells {
        let port_dirs = cell["port_directions"]
            .as_object()
            .expect("port_directions must be object");
        for (port_name, dir) in port_dirs {
            let dir_str = dir.as_str().expect("direction must be string");
            assert!(
                dir_str == "input" || dir_str == "output",
                "Cell {}.{} has invalid netlistsvg port_direction: {}",
                cell_name,
                port_name,
                dir_str
            );
        }
    }

    // Power/ground symbols must be emitted as netlistsvg vcc/gnd cells with port A
    assert!(
        cells.values().any(|c| {
            c["type"] == "vcc"
                && c["attributes"]["power_symbol"] == 1
                && c["attributes"]["ref"] == "VCC"
                && c["connections"]["A"].is_array()
        }),
        "VCC power symbol cells must be emitted as type=vcc with port A"
    );
    assert!(
        cells.values().any(|c| {
            c["type"] == "gnd"
                && c["attributes"]["power_symbol"] == 1
                && c["attributes"]["ref"] == "GND"
                && c["connections"]["A"].is_array()
        }),
        "GND power symbol cells must be emitted as type=gnd with port A"
    );
    // 2-pin passives must use netlistsvg analog symbol types with ref/value attributes
    assert_eq!(cells["C1"]["type"], "c_v");
    assert_eq!(cells["C1"]["attributes"]["ref"], "C1");
    assert_eq!(cells["C1"]["attributes"]["value"], "100n");
    assert_eq!(cells["R1"]["type"], "r_v");
    assert_eq!(cells["R1"]["attributes"]["ref"], "R1");
    assert_eq!(cells["R1"]["attributes"]["value"], "10k");

    // 2. --flat --no-power-symbols: continuous power/ground wires with shared bit IDs
    let flat_out = kinema_cmd()
        .args(["graph", "--flat", "--no-power-symbols", "examples/timer_core.v"])
        .output()
        .expect("failed to execute kinema graph --flat --no-power-symbols");
    assert!(flat_out.status.success());
    let flat_parsed: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&flat_out.stdout)).expect("valid JSON");
    let flat_top = &flat_parsed["modules"]["timer_core"];
    let netnames = &flat_top["netnames"];
    assert!(netnames.get("VCC").is_some(), "VCC net must exist in netnames");
    assert!(netnames.get("GND").is_some(), "GND net must exist in netnames");

    let u1_vcc_bits = &flat_top["cells"]["U1"]["connections"]["VCC"];
    let c1_a_bits = &flat_top["cells"]["C1"]["connections"]["A"];
    assert_eq!(u1_vcc_bits, c1_a_bits, "U1.VCC and C1.A must share the same bit ID for VCC net");

    let u1_gnd_bits = &flat_top["cells"]["U1"]["connections"]["GND"];
    let c1_b_bits = &flat_top["cells"]["C1"]["connections"]["B"];
    assert_eq!(u1_gnd_bits, c1_b_bits, "U1.GND and C1.B must share the same bit ID for GND net");

    assert_ne!(u1_vcc_bits, u1_gnd_bits, "VCC and GND must have distinct bit IDs");
}

#[test]
fn test_cli_gen_leaf() {
    let output = kinema_cmd()
        .args(["gen-leaf", "ATmega328P", "--prefix", "U", "--footprint", "Package_QFP:TQFP-32_7x7mm_P0.8mm"])
        .output()
        .expect("failed to execute kinema gen-leaf");
    assert!(output.status.success(), "kinema gen-leaf must exit 0: {:?}", String::from_utf8_lossy(&output.stderr));
    
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("module ATmega328P"));
    assert!(stdout.contains("Package_QFP:TQFP-32_7x7mm_P0.8mm"));
}

#[test]
fn test_cli_check_strict_missing_board() {
    let output = kinema_cmd()
        .args(["check", "--strict", "--json", "examples/timer_core.v"])
        .output()
        .expect("failed to execute kinema check");
    assert!(!output.status.success(), "kinema check --strict without board must exit non-zero");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["ok"], false);
    let diags = parsed["diagnostics"].as_array().unwrap();
    assert!(diags.iter().any(|d| d["code"] == "board-missing" && d["severity"] == "error"));
}

#[test]
fn test_cli_check_signoff_alias_missing_board() {
    let output = kinema_cmd()
        .args(["check", "--signoff", "--json", "examples/timer_core.v"])
        .output()
        .expect("failed to execute kinema check");
    assert!(!output.status.success(), "kinema check --signoff without board must exit non-zero");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["ok"], false);
    let diags = parsed["diagnostics"].as_array().unwrap();
    assert!(diags.iter().any(|d| d["code"] == "board-missing" && d["severity"] == "error"));
}

#[test]
fn test_cli_check_normal_skip_note() {
    let output = kinema_cmd()
        .args(["check", "examples/timer_core.v"])
        .output()
        .expect("failed to execute kinema check");
    assert!(output.status.success(), "kinema check without board must exit 0 in normal mode");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Board equivalence and DRC checks were skipped"));
}

#[test]
fn test_cli_check_specified_board_missing() {
    let output = kinema_cmd()
        .args(["check", "--json", "examples/timer_core.v", "nonexistent.kicad_pcb"])
        .output()
        .expect("failed to execute kinema check");
    assert!(!output.status.success(), "kinema check with nonexistent specified board must exit non-zero");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["ok"], false);
    let diags = parsed["diagnostics"].as_array().unwrap();
    assert!(diags.iter().any(|d| d["code"] == "board-missing" && d["severity"] == "error"));
}

#[test]
fn test_cli_check_matching_board() {
    let output = kinema_cmd()
        .args([
            "check",
            "--json",
            "examples/timer_core.v",
            "crates/kinema-equiv/tests/fixtures/timer_core_matching.kicad_pcb",
        ])
        .output()
        .expect("failed to execute kinema check");
    assert!(output.status.success(), "kinema check with matching board must exit 0: {:?}", String::from_utf8_lossy(&output.stderr));

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["ok"], true);
    // Equiv stage diagnostics should contain no errors
    let diags = parsed["diagnostics"].as_array().unwrap();
    assert!(!diags.iter().any(|d| d["stage"] == "equiv" && d["severity"] == "error"));
}

#[test]
fn test_cli_check_misconnected_board() {
    let output = kinema_cmd()
        .args([
            "check",
            "--json",
            "examples/timer_core.v",
            "crates/kinema-equiv/tests/fixtures/timer_core_misconnected.kicad_pcb",
        ])
        .output()
        .expect("failed to execute kinema check");
    assert!(!output.status.success(), "kinema check with misconnected board must exit non-zero");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["ok"], false);
    let diags = parsed["diagnostics"].as_array().unwrap();
    assert!(diags.iter().any(|d| d["code"] == "net-partition-mismatch" && d["severity"] == "error"));
}

#[test]
fn test_cli_check_elab_error_duplicate_refdes() {
    let bad_verilog = get_workspace_root().join("target/bad_dup_refdes.v");
    std::fs::write(&bad_verilog, r#"
module top ();
    wire n1;
    wire n2;
    R R1 (.A(n1), .B(n2));
    R R1 (.A(n1), .B(n2));
endmodule
"#).unwrap();

    let output = kinema_cmd()
        .args(["check", "--stage", "lint", "--json", "target/bad_dup_refdes.v"])
        .output()
        .expect("failed to execute kinema check");
    assert!(!output.status.success(), "kinema check on duplicate refdes must exit non-zero");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["ok"], false);
    let diags = parsed["diagnostics"].as_array().unwrap();
    assert!(diags.iter().any(|d| d["stage"] == "lint" && d["code"] == "elab-error" && d["severity"] == "error"));

    let _ = std::fs::remove_file(bad_verilog);
}

#[test]
fn test_cli_guide_subcommand() {
    // 1. Overview listing
    let output = kinema_cmd()
        .args(["guide", "--plain"])
        .output()
        .expect("failed to execute kinema guide");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("kinema Documentation & Topic Index"));
    assert!(stdout.contains("kinema guide identity"));

    // 2. Specific topic
    let output_topic = kinema_cmd()
        .args(["guide", "identity", "--plain"])
        .output()
        .expect("failed to execute kinema guide identity");
    assert!(output_topic.status.success());
    let stdout_topic = String::from_utf8_lossy(&output_topic.stdout);
    assert!(stdout_topic.contains("Component Identity"));
    assert!(stdout_topic.contains("kinema explain identity-missing"));
}

#[test]
fn test_cli_explain_subcommand() {
    let output = kinema_cmd()
        .args(["explain", "identity-missing", "--plain"])
        .output()
        .expect("failed to execute kinema explain");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Rule: `identity-missing`"));
    assert!(stdout.contains("kinema guide identity"));

    // JSON mode
    let output_json = kinema_cmd()
        .args(["explain", "identity-missing", "--json"])
        .output()
        .expect("failed to execute kinema explain --json");
    assert!(output_json.status.success());
    let stdout_json = String::from_utf8_lossy(&output_json.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout_json).expect("valid json");
    assert_eq!(parsed["id"], "identity-missing");
    assert_eq!(parsed["category"], "rule");
}

#[test]
fn test_cli_graph_single_file_loads_project_libraries() {
    let temp_dir = std::env::temp_dir().join(format!(
        "kinema_e2e_graph_libs_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(temp_dir.join("src")).unwrap();
    std::fs::create_dir_all(temp_dir.join("lib")).unwrap();

    std::fs::write(
        temp_dir.join("kinema.toml"),
        r#"[project]
name = "graph_test"
sources = ["src/*.v"]
libraries = ["lib/*.v"]
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("lib/custom.v"),
        r#"(* prefix = "U" *)
module custom_ic (
    (* pad = "1", etype = "power_in" *) inout VCC,
    (* pad = "2", etype = "output" *) inout OUT
);
endmodule
(* prefix = "R" *)
module custom_res (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("src/top.v"),
        r#"module top ();
    wire vcc;
    wire sig;
    custom_ic u1 (.VCC(vcc), .OUT(sig));
    custom_res r1 (.A(sig), .B(vcc));
endmodule
"#,
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_kinema"))
        .current_dir(&temp_dir)
        .args(["graph", "src/top.v"])
        .output()
        .expect("failed to execute kinema graph src/top.v");

    let _ = std::fs::remove_dir_all(&temp_dir);

    assert!(
        output.status.success(),
        "kinema graph src/top.v must load libraries from kinema.toml: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("valid JSON");
    let cells = &parsed["modules"]["top"]["cells"];
    assert_eq!(cells["u1"]["port_directions"]["VCC"], "input");
    assert_eq!(cells["u1"]["port_directions"]["OUT"], "output");
    assert_eq!(cells["r1"]["port_directions"]["A"], "input");
    assert_eq!(cells["r1"]["port_directions"]["B"], "input");
}

#[test]
fn test_cli_graph_hierarchical_and_out_dir() {
    let temp_dir = std::env::temp_dir().join(format!(
        "kinema_e2e_graph_hier_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(temp_dir.join("src")).unwrap();
    std::fs::create_dir_all(temp_dir.join("lib")).unwrap();

    std::fs::write(
        temp_dir.join("kinema.toml"),
        r#"[project]
name = "hier_test"
sources = ["src/*.v"]
libraries = ["lib/*.v"]
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("lib/parts.v"),
        r#"(* prefix = "R" *)
module res (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule
(* prefix = "U" *)
module reg_ic (
    (* pad = "1", etype = "power_in" *) inout VIN,
    (* pad = "2", etype = "power_out" *) inout VOUT,
    (* pad = "3", etype = "power_in" *) inout GND
);
endmodule
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("src/top.v"),
        r#"module power_stage (
    (* etype = "power_in" *) inout VIN,
    (* etype = "power_out" *) inout V3V3,
    (* etype = "power_in" *) inout GND
);
    reg_ic u_reg (.VIN(VIN), .VOUT(V3V3), .GND(GND));
endmodule

module signal_stage (
    (* etype = "power_in" *) inout V3V3,
    (* etype = "power_in" *) inout GND,
    (* etype = "output" *) inout SIG_OUT
);
    res r_pu (.A(V3V3), .B(SIG_OUT));
    res r_pd (.A(SIG_OUT), .B(GND));
endmodule

module top ();
    wire vin;
    wire v3v3;
    wire gnd;
    wire sig;
    power_stage pwr (.VIN(vin), .V3V3(v3v3), .GND(gnd));
    signal_stage sig_blk (.V3V3(v3v3), .GND(gnd), .SIG_OUT(sig));
endmodule
"#,
    )
    .unwrap();

    // 1. Default hierarchical top view keeps child modules as blocks (not flattened)
    let top_out = Command::new(env!("CARGO_BIN_EXE_kinema"))
        .current_dir(&temp_dir)
        .args(["graph"])
        .output()
        .expect("run kinema graph");
    assert!(
        top_out.status.success(),
        "kinema graph failed: {}",
        String::from_utf8_lossy(&top_out.stderr)
    );
    let top_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&top_out.stdout)).expect("valid JSON");
    let top_cells = top_json["modules"]["top"]["cells"].as_object().unwrap();
    assert_eq!(top_cells["pwr"]["type"], "power_stage");
    assert_eq!(top_cells["sig_blk"]["type"], "signal_stage");
    assert!(!top_cells.contains_key("u_reg"), "top sheet must not flatten child module internals");

    // 2. --module signal_stage emits signal_stage sheet with its ports and internal cells
    let sub_out = Command::new(env!("CARGO_BIN_EXE_kinema"))
        .current_dir(&temp_dir)
        .args(["graph", "--module", "signal_stage"])
        .output()
        .expect("run kinema graph --module signal_stage");
    assert!(
        sub_out.status.success(),
        "kinema graph --module failed: {}",
        String::from_utf8_lossy(&sub_out.stderr)
    );
    let sub_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&sub_out.stdout)).expect("valid JSON");
    let sub_mod = &sub_json["modules"]["signal_stage"];
    assert!(sub_mod["ports"]["SIG_OUT"].is_object(), "subsheet must include module ports");
    assert!(sub_mod["cells"]["r_pu"].is_object());
    assert!(sub_mod["cells"]["r_pd"].is_object());

    // 3. --out-dir writes one JSON sheet per non-leaf module
    let out_dir = temp_dir.join("sheets");
    let dir_out = Command::new(env!("CARGO_BIN_EXE_kinema"))
        .current_dir(&temp_dir)
        .args(["graph", "--out-dir", out_dir.to_str().unwrap()])
        .output()
        .expect("run kinema graph --out-dir");
    assert!(
        dir_out.status.success(),
        "kinema graph --out-dir failed: {}",
        String::from_utf8_lossy(&dir_out.stderr)
    );
    assert!(out_dir.join("top.json").exists());
    assert!(out_dir.join("power_stage.json").exists());
    assert!(out_dir.join("signal_stage.json").exists());
    assert!(!out_dir.join("res.json").exists(), "leaf modules must not get sheets");

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_graph_single_file_loads_sibling_sources() {
    let temp_dir = std::env::temp_dir().join(format!(
        "kinema_e2e_graph_siblings_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(temp_dir.join("src")).unwrap();
    std::fs::create_dir_all(temp_dir.join("lib")).unwrap();

    std::fs::write(
        temp_dir.join("kinema.toml"),
        r#"[project]
name = "sibling_test"
sources = ["src/*.v"]
libraries = ["lib/*.v"]
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("lib/parts.v"),
        r#"(* prefix = "D", value = "1N5819" *)
module diode_part (
    (* pad = "1", etype = "passive" *) inout K,
    (* pad = "2", etype = "passive" *) inout A
);
endmodule
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("src/power.v"),
        r#"module power (
    (* etype = "power_in" *) inout VIN,
    (* etype = "power_out" *) inout VOUT
);
    diode_part d_prot (.A(VIN), .K(VOUT));
endmodule
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("src/top.v"),
        r#"module top ();
    wire vin;
    wire vout;
    power pwr (.VIN(vin), .VOUT(vout));
endmodule
"#,
    )
    .unwrap();

    // 1. kinema graph src/top.v must load sibling src/power.v
    let top_out = Command::new(env!("CARGO_BIN_EXE_kinema"))
        .current_dir(&temp_dir)
        .args(["graph", "src/top.v"])
        .output()
        .expect("run kinema graph src/top.v");
    assert!(
        top_out.status.success(),
        "kinema graph src/top.v must load sibling sources: {}",
        String::from_utf8_lossy(&top_out.stderr)
    );
    let top_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&top_out.stdout)).expect("valid JSON");
    assert!(top_json["modules"]["top"]["cells"]["pwr"].is_object());

    // 2. kinema graph src/power.v infers and renders the power sheet with diode symbol d_v
    let pwr_out = Command::new(env!("CARGO_BIN_EXE_kinema"))
        .current_dir(&temp_dir)
        .args(["graph", "src/power.v"])
        .output()
        .expect("run kinema graph src/power.v");
    assert!(
        pwr_out.status.success(),
        "kinema graph src/power.v failed: {}",
        String::from_utf8_lossy(&pwr_out.stderr)
    );
    let pwr_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&pwr_out.stdout)).expect("valid JSON");
    let d_cell = &pwr_json["modules"]["power"]["cells"]["d_prot"];
    assert_eq!(d_cell["type"], "d_v");
    assert_eq!(d_cell["attributes"]["ref"], "d_prot");
    assert_eq!(d_cell["attributes"]["value"], "1N5819");
    assert!(d_cell["connections"]["A"].is_array());
    assert!(d_cell["connections"]["B"].is_array());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_check_reports_missing_config_paths_and_empty_globs() {
    let temp_dir = std::env::temp_dir().join(format!(
        "kinema_e2e_config_paths_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(temp_dir.join("src")).unwrap();

    std::fs::write(
        temp_dir.join("src/top.v"),
        r#"(* prefix = "R" *)
module res (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule
module top ();
    wire n1;
    wire n2;
    res r1 (.A(n1), .B(n2));
    res r2 (.A(n1), .B(n2));
endmodule
"#,
    )
    .unwrap();

    // 1. Nonexistent literal library path must produce an error pointing at kinema.toml
    std::fs::write(
        temp_dir.join("kinema.toml"),
        r#"[project]
name = "cfg_err"
sources = ["src/*.v"]
libraries = ["nonexistent/typo.v"]
"#,
    )
    .unwrap();

    let err_out = Command::new(env!("CARGO_BIN_EXE_kinema"))
        .current_dir(&temp_dir)
        .args(["check", "--stage", "lint", "--json"])
        .output()
        .expect("run kinema check with missing literal path");
    assert!(
        !err_out.status.success(),
        "nonexistent literal library path in kinema.toml must fail check"
    );
    let err_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&err_out.stdout)).expect("valid JSON");
    let diags = err_json["diagnostics"].as_array().unwrap();
    assert!(
        diags.iter().any(|d| {
            d["code"] == "io-error"
                && d["severity"] == "error"
                && d["location"]["file"] == "kinema.toml"
                && d["message"].as_str().unwrap_or("").contains("nonexistent/typo.v")
        }),
        "expected io-error pointing at kinema.toml, got: {:?}",
        diags
    );

    // 2. Zero-match glob must emit a warning pointing at kinema.toml (without failing)
    std::fs::write(
        temp_dir.join("kinema.toml"),
        r#"[project]
name = "cfg_warn"
sources = ["src/*.v"]
libraries = ["empty_libs/*.v"]
"#,
    )
    .unwrap();

    let warn_out = Command::new(env!("CARGO_BIN_EXE_kinema"))
        .current_dir(&temp_dir)
        .args(["check", "--stage", "parse", "--json"])
        .output()
        .expect("run kinema check with empty glob");
    let _ = std::fs::remove_dir_all(&temp_dir);

    assert!(
        warn_out.status.success(),
        "empty glob warning must not fail check: {}",
        String::from_utf8_lossy(&warn_out.stdout)
    );
    let warn_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&warn_out.stdout)).expect("valid JSON");
    let warn_diags = warn_json["diagnostics"].as_array().unwrap();
    assert!(
        warn_diags.iter().any(|d| {
            d["code"] == "io-error"
                && d["severity"] == "warning"
                && d["location"]["file"] == "kinema.toml"
                && d["message"].as_str().unwrap_or("").contains("empty_libs/*.v")
        }),
        "expected io-error warning pointing at kinema.toml, got: {:?}",
        warn_diags
    );
}

#[test]
fn test_cli_rules_defaults_next_to_board_and_applies_rules_section() {
    let temp_dir = std::env::temp_dir().join(format!(
        "kinema_e2e_rules_board_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(temp_dir.join("src")).unwrap();

    // [project] omits board -> must default to board.kicad_pcb (#11)
    std::fs::write(
        temp_dir.join("kinema.toml"),
        r#"[project]
name = "rules_test"
sources = ["src/*.v"]
libraries = []

[rules]
preset = "jlcpcb-2layer"
default = { track_width = "0.18mm" }
"#,
    )
    .unwrap();

    // Pre-existing board.kicad_pro edited in KiCad must be merged, not wiped (#12)
    std::fs::write(
        temp_dir.join("board.kicad_pro"),
        r#"{
  "board": {
    "design_settings": {
      "rules": {
        "max_error": 0.005
      }
    }
  },
  "pcbnew": { "keep_me": 42 }
}
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("src/top.v"),
        r#"(* prefix = "R" *)
module res (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule
module my_top ();
    (* width = "0.5mm", netclass = "Power" *) wire vcc;
    wire gnd;
    res r1 (.A(vcc), .B(gnd));
endmodule
"#,
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_kinema"))
        .current_dir(&temp_dir)
        .args(["rules"])
        .output()
        .expect("run kinema rules");
    assert!(
        out.status.success(),
        "kinema rules failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Must write next to board (board.kicad_pro / board.kicad_dru), NOT into src/
    assert!(temp_dir.join("board.kicad_pro").exists());
    assert!(temp_dir.join("board.kicad_dru").exists());
    assert!(!temp_dir.join("src/my_top.kicad_pro").exists());
    assert!(!temp_dir.join("src/my_top.kicad_dru").exists());

    let pro_text = std::fs::read_to_string(temp_dir.join("board.kicad_pro")).unwrap();
    let _ = std::fs::remove_dir_all(&temp_dir);

    let parsed: serde_json::Value = serde_json::from_str(&pro_text).expect("valid JSON");
    assert_eq!(parsed["pcbnew"]["keep_me"], 42);
    assert_eq!(parsed["board"]["design_settings"]["rules"]["max_error"], 0.005);
    assert_eq!(parsed["board"]["design_settings"]["rules"]["min_clearance"], 0.127);
    assert_eq!(parsed["board"]["design_settings"]["rules"]["min_copper_edge_clearance"], 0.3);

    let classes = parsed["net_settings"]["classes"].as_array().unwrap();
    let def = classes.iter().find(|c| c["name"] == "Default").unwrap();
    assert_eq!(def["clearance"], 0.127);
    assert_eq!(def["track_width"], 0.18);
    assert_eq!(def["via_diameter"], 0.6);
    assert_eq!(def["via_drill"], 0.3);
    assert!(classes.iter().any(|c| c["name"] == "Power" && c["track_width"] == 0.5));
}

#[test]
fn test_cli_rules_netclass_dimensions_without_dru_min_width() {
    let temp_dir = std::env::temp_dir().join(format!(
        "kinema_e2e_netclass_dims_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(temp_dir.join("src")).unwrap();

    std::fs::write(
        temp_dir.join("kinema.toml"),
        r#"[project]
name = "nc_dims_test"
sources = ["src/*.v"]
libraries = []

[rules]
preset = "jlcpcb-2layer"

[netclass.Power5V]
track_width = "1.0mm"
clearance = "0.2mm"
via_diameter = "0.8mm"
via_drill = "0.4mm"
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("src/top.v"),
        r#"(* prefix = "R" *)
module res (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule
module top ();
    (* netclass = "Power5V" *) wire v5;
    (* netclass = "Power3V3" *) wire v3v3;
    (* width = "0.4mm" *) wire hard_min_net;
    res r1 (.A(v5), .B(v3v3));
    res r2 (.A(v3v3), .B(hard_min_net));
endmodule
"#,
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_kinema"))
        .current_dir(&temp_dir)
        .args(["rules"])
        .output()
        .expect("run kinema rules");
    assert!(
        out.status.success(),
        "kinema rules failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let pro_text = std::fs::read_to_string(temp_dir.join("board.kicad_pro")).unwrap();
    let dru_text = std::fs::read_to_string(temp_dir.join("board.kicad_dru")).unwrap();
    let _ = std::fs::remove_dir_all(&temp_dir);

    let parsed: serde_json::Value = serde_json::from_str(&pro_text).expect("valid JSON");
    let classes = parsed["net_settings"]["classes"].as_array().unwrap();

    // [netclass.Power5V] applies all dimensions without requiring wire width
    let p5 = classes.iter().find(|c| c["name"] == "Power5V").expect("Power5V class");
    assert_eq!(p5["track_width"], 1.0);
    assert_eq!(p5["clearance"], 0.2);
    assert_eq!(p5["via_diameter"], 0.8);
    assert_eq!(p5["via_drill"], 0.4);

    // Wire-only netclass Power3V3 inherits [rules].default.clearance (0.127), not hardcoded 0.25
    let p3 = classes.iter().find(|c| c["name"] == "Power3V3").expect("Power3V3 class");
    assert_eq!(p3["clearance"], 0.127);

    // .kicad_dru must NOT emit min-width for v5, but MUST emit it for hard_min_net
    assert!(
        !dru_text.contains("Matchnet('v5')"),
        "netclass-only wire must not emit a hard min-width DRC rule: {}",
        dru_text
    );
    assert!(
        dru_text.contains("Matchnet('hard_min_net')") && dru_text.contains("(min 0.4mm)"),
        "wire with width attribute must still emit a hard min-width DRC rule: {}",
        dru_text
    );
}

#[test]
fn test_cli_check_relative_fp_lib_table_kiprjmod() {
    let temp_dir = std::env::temp_dir().join(format!(
        "kinema_e2e_kiprjmod_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(temp_dir.join("src")).unwrap();
    std::fs::create_dir_all(temp_dir.join("footprints/mylib.pretty")).unwrap();

    std::fs::write(
        temp_dir.join("kinema.toml"),
        r#"[project]
name = "kiprjmod_test"
sources = ["src/*.v"]
libraries = []
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("fp-lib-table"),
        r#"(fp_lib_table
  (version 7)
  (lib (name "mylib")(type "KiCad")(uri "${KIPRJMOD}/footprints/mylib.pretty")(options "")(descr ""))
)
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("footprints/mylib.pretty/MyPart.kicad_mod"),
        r#"(footprint "MyPart"
  (pad "1" smd rect (at -1 0) (size 1 1) (layers "F.Cu"))
  (pad "2" smd rect (at 1 0) (size 1 1) (layers "F.Cu"))
)
"#,
    )
    .unwrap();

    std::fs::write(
        temp_dir.join("src/top.v"),
        r#"(* prefix = "R", footprint = "mylib:MyPart" *)
module my_res (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule
module top ();
    wire n1;
    wire n2;
    (* id = "r1", ref = "R1" *) my_res r1 (.A(n1), .B(n2));
    (* id = "r2", ref = "R2" *) my_res r2 (.A(n1), .B(n2));
endmodule
"#,
    )
    .unwrap();

    // 1. Implicit discovery of project fp-lib-table
    let out1 = Command::new(env!("CARGO_BIN_EXE_kinema"))
        .current_dir(&temp_dir)
        .args(["check", "--stage", "lint"])
        .output()
        .expect("failed to execute kinema check --stage lint");
    assert!(
        out1.status.success(),
        "implicit fp-lib-table discovery must resolve ${{KIPRJMOD}}: stdout={}, stderr={}",
        String::from_utf8_lossy(&out1.stdout),
        String::from_utf8_lossy(&out1.stderr)
    );

    // 2. Explicit relative --fp-lib-table fp-lib-table
    let out2 = Command::new(env!("CARGO_BIN_EXE_kinema"))
        .current_dir(&temp_dir)
        .args(["check", "--stage", "lint", "--fp-lib-table", "fp-lib-table"])
        .output()
        .expect("failed to execute kinema check --stage lint --fp-lib-table fp-lib-table");
    let _ = std::fs::remove_dir_all(&temp_dir);
    assert!(
        out2.status.success(),
        "relative --fp-lib-table must resolve ${{KIPRJMOD}}: stdout={}, stderr={}",
        String::from_utf8_lossy(&out2.stdout),
        String::from_utf8_lossy(&out2.stderr)
    );
}
