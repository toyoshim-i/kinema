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
    let output = kinema_cmd()
        .args(["graph", "examples/timer_core.v"])
        .output()
        .expect("failed to execute kinema graph");
    assert!(output.status.success(), "kinema graph must exit 0: {:?}", String::from_utf8_lossy(&output.stderr));
    
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("output must be valid JSON");
    assert_eq!(parsed["creator"], "kinema");

    let top = &parsed["modules"]["timer_core"];
    let netnames = &top["netnames"];
    assert!(netnames.get("VCC").is_some(), "VCC net must exist in netnames");
    assert!(netnames.get("GND").is_some(), "GND net must exist in netnames");

    let u1_vcc_bits = &top["cells"]["U1"]["connections"]["VCC"];
    let c1_a_bits = &top["cells"]["C1"]["connections"]["A"];
    assert_eq!(u1_vcc_bits, c1_a_bits, "U1.VCC and C1.A must share the same bit ID for VCC net");

    let u1_gnd_bits = &top["cells"]["U1"]["connections"]["GND"];
    let c1_b_bits = &top["cells"]["C1"]["connections"]["B"];
    assert_eq!(u1_gnd_bits, c1_b_bits, "U1.GND and C1.B must share the same bit ID for GND net");

    assert_ne!(u1_vcc_bits, u1_gnd_bits, "VCC and GND must have distinct bit IDs");

    // Verify all port_directions are strictly "input" or "output" for netlistsvg compatibility
    let cells = top["cells"].as_object().expect("cells must be object");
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
    assert_eq!(cells["U1"]["port_directions"]["VCC"], "input");
    assert_eq!(cells["U1"]["port_directions"]["OUT"], "output");
    assert_eq!(cells["R1"]["port_directions"]["A"], "input");
    assert_eq!(cells["R1"]["port_directions"]["B"], "input");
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
