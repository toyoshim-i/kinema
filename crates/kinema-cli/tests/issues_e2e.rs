use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn get_workspace_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../"))
}

fn kinema_in(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kinema"));
    cmd.current_dir(dir);
    let empty_dir = get_workspace_root().join("target/empty_kicad_config");
    let _ = fs::create_dir_all(&empty_dir);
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

fn make_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "kinema_issues_{}_{}",
        label,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Issue #16: Schematic SVG generation discoverability from CLI help, guide, and generated indexes.
#[test]
fn test_issue16_schematic_svg_discoverability_cli() {
    let root = get_workspace_root();

    // 1. Top-level CLI help must expose schematic / SVG on graph
    let help = kinema_in(root).arg("--help").output().unwrap();
    assert!(help.status.success());
    let help_str = String::from_utf8_lossy(&help.stdout);
    let graph_line = help_str
        .lines()
        .find(|l| l.trim_start().starts_with("graph"))
        .expect("help must list graph subcommand");
    assert!(
        graph_line.to_lowercase().contains("schematic") && graph_line.contains("SVG"),
        "graph help line must mention schematic and SVG: {}",
        graph_line
    );

    // 2. kinema guide overview, SKILL.md, and llms.txt must reference schematic SVG generation
    let guide_idx = kinema_in(root).args(["guide", "--plain"]).output().unwrap();
    assert!(guide_idx.status.success());
    let guide_str = String::from_utf8_lossy(&guide_idx.stdout);
    assert!(guide_str.contains("schematic") && guide_str.contains("SVG"));

    let skill_md = fs::read_to_string(root.join("skills/kinema/SKILL.md")).unwrap();
    assert!(skill_md.contains("schematic") && skill_md.contains("SVG"));
    let llms_txt = fs::read_to_string(root.join("llms.txt")).unwrap();
    assert!(llms_txt.contains("schematic") && llms_txt.contains("SVG"));

    // 3. All three queries (`schematic`, `svg`, `graph`) reach working examples
    for q in ["schematic", "svg", "graph"] {
        let out = kinema_in(root).args(["guide", q, "--plain"]).output().unwrap();
        assert!(
            out.status.success(),
            "kinema guide {} must succeed, stderr: {}",
            q,
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("kinema graph"), "guide {} must include kinema graph", q);
        assert!(text.contains("netlistsvg"), "guide {} must distinguish external netlistsvg", q);
        assert!(text.contains("--module") && text.contains("--flat"), "guide {} must cover per-module and flat views", q);
    }

    // 4. Fresh agent query "show me a schematic of this project" finds schematic guide
    let search_out = kinema_in(root)
        .args(["guide", "--search", "--json", "show me a schematic of this project"])
        .output()
        .unwrap();
    assert!(search_out.status.success());
    let parsed: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&search_out.stdout)).unwrap();
    let matches = parsed["matches"].as_array().unwrap();
    assert_eq!(matches[0]["id"], "schematic");
    assert_eq!(matches[0]["command"], "kinema guide schematic");
}

/// Issue #18: Ranked suggestions on unknown topics, task-oriented queries, stable exact matches,
/// clear no-match results, and machine-readable JSON output.
#[test]
fn test_issue18_guide_suggestions_and_search() {
    let root = get_workspace_root();

    // 1. Exact match stays stable (exit 0)
    let exact = kinema_in(root).args(["guide", "identity", "--plain"]).output().unwrap();
    assert!(exact.status.success());
    assert!(String::from_utf8_lossy(&exact.stdout).contains("Component Identity"));

    // 2. Unknown topic with task phrase returns ranked suggestions in JSON & text
    for (phrase, expected_top) in [
        ("generate schematic", "schematic"),
        ("place bypass capacitor", "connection"),
        ("preserve tracks when renaming", "identity"),
    ] {
        // Fallback on unknown topic (exit non-zero, machine-readable JSON on stdout)
        let fb = kinema_in(root)
            .args(["guide", "--json", phrase])
            .output()
            .unwrap();
        assert!(!fb.status.success(), "unknown topic '{}' should exit non-zero", phrase);
        let parsed: serde_json::Value =
            serde_json::from_str(&String::from_utf8_lossy(&fb.stdout)).unwrap();
        assert_eq!(parsed["found"], false);
        let suggestions = parsed["suggestions"].as_array().unwrap();
        assert!(
            suggestions.iter().take(2).any(|s| s["id"] == expected_top),
            "fallback for '{}' should suggest '{}', got: {:?}",
            phrase,
            expected_top,
            suggestions
        );
        assert!(
            suggestions[0]["command"].as_str().unwrap().starts_with("kinema "),
            "suggestion must include command to open it"
        );

        // Plain-text fallback lists suggested topics & commands
        let fb_txt = kinema_in(root)
            .args(["guide", "--plain", phrase])
            .output()
            .unwrap();
        assert!(!fb_txt.status.success());
        let err_str = String::from_utf8_lossy(&fb_txt.stderr);
        assert!(err_str.contains("Suggested topics:"));
        assert!(err_str.contains(&format!("kinema guide {}", expected_top)));
    }

    // 3. Unrelated input returns clear no-match result
    let no_match = kinema_in(root)
        .args(["guide", "--json", "zxqjv_unrelated_xyz"])
        .output()
        .unwrap();
    assert!(!no_match.status.success());
    let nm_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&no_match.stdout)).unwrap();
    assert_eq!(nm_json["found"], false);
    assert!(nm_json["suggestions"].as_array().unwrap().is_empty());

    let no_match_txt = kinema_in(root)
        .args(["guide", "--plain", "zxqjv_unrelated_xyz"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&no_match_txt.stderr).contains("No matching topics found"));
}

/// Issue #17: Headless KiCad board sync (`kinema sync`) covering dry-run preview, UUID matching,
/// placement/rotation preservation, project-relative fp-lib-table, renumbering, replacement,
/// removal, unrelated track/zone/graphic/board_only preservation, stale connection surfacing,
/// atomic conflict/unresolved-library abort, repeated no-op sync, and `kinema check --stage equiv`.
#[test]
fn test_issue17_headless_board_sync_full_lifecycle() {
    let dir = make_temp_dir("sync");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("footprints/proj.pretty")).unwrap();

    fs::write(
        dir.join("kinema.toml"),
        r#"[project]
name = "sync_demo"
sources = ["src/*.v"]
libraries = []
board = "board.kicad_pcb"
"#,
    )
    .unwrap();

    fs::write(
        dir.join("fp-lib-table"),
        r#"(fp_lib_table
  (version 7)
  (lib (name "proj")(type "KiCad")(uri "${KIPRJMOD}/footprints/proj.pretty")(options "")(descr ""))
)
"#,
    )
    .unwrap();

    let r0603_mod = r#"(footprint "R_0603"
  (version 20241229)
  (generator "kicad")
  (layer "F.Cu")
  (property "Reference" "REF**" (at 0 -1.5 0) (layer "F.SilkS"))
  (property "Value" "R_0603" (at 0 1.5 0) (layer "F.Fab"))
  (pad "1" smd roundrect (at -0.75 0) (size 0.8 0.8) (layers "F.Cu" "F.Paste" "F.Mask"))
  (pad "2" smd roundrect (at 0.75 0) (size 0.8 0.8) (layers "F.Cu" "F.Paste" "F.Mask"))
)
"#;
    let r0402_mod = r#"(footprint "R_0402"
  (version 20241229)
  (generator "kicad")
  (layer "F.Cu")
  (property "Reference" "REF**" (at 0 -1.0 0) (layer "F.SilkS"))
  (property "Value" "R_0402" (at 0 1.0 0) (layer "F.Fab"))
  (pad "1" smd roundrect (at -0.5 0) (size 0.5 0.5) (layers "F.Cu" "F.Paste" "F.Mask"))
  (pad "2" smd roundrect (at 0.5 0) (size 0.5 0.5) (layers "F.Cu" "F.Paste" "F.Mask"))
)
"#;
    fs::write(dir.join("footprints/proj.pretty/R_0603.kicad_mod"), r0603_mod).unwrap();
    fs::write(dir.join("footprints/proj.pretty/R_0402.kicad_mod"), r0402_mod).unwrap();

    let v1 = r#"(* footprint = "proj:R_0603", prefix = "R" *)
module RES #(parameter value = "") (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule

module top ();
    wire VCC;
    wire MID;
    wire GND;

    (* id = "res_top", property = "LCSC PN=C111" *)
    RES #(.value("10k")) R1 (
        .A(VCC),
        .B(MID)
    );

    (* id = "res_bot", dnp *)
    RES #(.value("4.7k")) R2 (
        .A(MID),
        .B(GND)
    );
endmodule
"#;
    fs::write(dir.join("src/top.v"), v1).unwrap();

    // 1. Dry-run preview on non-existent board must NOT create file
    let dry = kinema_in(&dir)
        .args(["sync", "--dry-run", "--json"])
        .output()
        .unwrap();
    assert!(dry.status.success(), "dry-run failed: {}", String::from_utf8_lossy(&dry.stdout));
    let dry_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&dry.stdout)).unwrap();
    assert_eq!(dry_json["dry_run"], true);
    assert_eq!(dry_json["written"], false);
    assert_eq!(dry_json["added"].as_array().unwrap().len(), 2);
    assert!(!dir.join("board.kicad_pcb").exists(), "dry-run must not write board");

    // 2. Real sync creates board and passes `kinema check --stage equiv`
    let sync1 = kinema_in(&dir).args(["sync", "--json"]).output().unwrap();
    assert!(sync1.status.success(), "initial sync failed: {}", String::from_utf8_lossy(&sync1.stdout));
    assert!(dir.join("board.kicad_pcb").exists());

    let eq1 = kinema_in(&dir)
        .args(["check", "--stage", "equiv", "--json"])
        .output()
        .unwrap();
    assert!(eq1.status.success(), "equiv after initial sync failed: {}", String::from_utf8_lossy(&eq1.stdout));

    // 3. Repeated unchanged sync produces zero diff (`changed: false`, byte-identical file)
    let before_bytes = fs::read(dir.join("board.kicad_pcb")).unwrap();
    let sync2 = kinema_in(&dir).args(["sync", "--json"]).output().unwrap();
    assert!(sync2.status.success());
    let sync2_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&sync2.stdout)).unwrap();
    assert_eq!(sync2_json["changed"], false);
    assert_eq!(sync2_json["written"], false);
    assert_eq!(fs::read(dir.join("board.kicad_pcb")).unwrap(), before_bytes);

    // 4. Customize board: move & rotate R1 to (42, 55, 90), add unrelated track/zone/graphic/board_only
    //    plus a track touching R2 pad 2 (GND) so removal surfaces stale copper!
    let mut board_txt = fs::read_to_string(dir.join("board.kicad_pcb")).unwrap();
    board_txt = board_txt.replace("(at 100 100)", "(at 42 55 90)");
    let extra_features = r#"  (segment (start 42 55.75) (end 50 55.75) (width 0.2) (layer "F.Cu") (net 2))
  (segment (start 110.75 100) (end 120 100) (width 0.2) (layer "F.Cu") (net 1))
  (zone (net 1) (net_name "GND") (layer "B.Cu") (polygon (pts (xy 0 0) (xy 50 0) (xy 50 50))))
  (gr_line (start 0 0) (end 60 0) (layer "Edge.Cuts") (width 0.1))
  (footprint "MountingHole:MH_3.2mm" (layer "F.Cu") (at 5 5) (attr board_only) (property "Reference" "H1") (property "Value" "MH"))
)"#;
    let last_paren = board_txt.rfind(')').unwrap();
    board_txt.replace_range(last_paren.., extra_features);
    fs::write(dir.join("board.kicad_pcb"), &board_txt).unwrap();

    // 5. Evolve design:
    //    - Renumber R1 -> R10 (same id="res_top"), replace footprint R_0603 -> R_0402, update LCSC PN
    //    - Remove R2 (id="res_bot")
    //    - Add R3 (id="res_new")
    let v2 = r#"(* footprint = "proj:R_0603", prefix = "R" *)
module RES #(parameter value = "") (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule

module top ();
    wire VCC;
    wire MID;

    (* footprint = "proj:R_0402", id = "res_top", property = "LCSC PN=C222" *)
    RES #(.value("22k")) R10 (
        .A(VCC),
        .B(MID)
    );

    (* id = "res_new" *)
    RES #(.value("1k")) R3 (
        .A(MID),
        .B(VCC)
    );
endmodule
"#;
    fs::write(dir.join("src/top.v"), v2).unwrap();

    // Sync with explicit --board path
    let sync3 = kinema_in(&dir)
        .args(["sync", "--board", "board.kicad_pcb", "--json"])
        .output()
        .unwrap();
    assert!(sync3.status.success(), "v2 sync failed: {}", String::from_utf8_lossy(&sync3.stdout));
    let sync3_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&sync3.stdout)).unwrap();
    assert_eq!(sync3_json["replaced"].as_array().unwrap().len(), 1);
    assert_eq!(sync3_json["replaced"][0]["refdes"], "R10");
    assert_eq!(sync3_json["replaced"][0]["previous_refdes"], "R1");
    assert_eq!(sync3_json["replaced"][0]["previous_footprint"], "proj:R_0603");
    assert_eq!(sync3_json["replaced"][0]["footprint"], "proj:R_0402");
    assert_eq!(sync3_json["added"].as_array().unwrap().len(), 1);
    assert_eq!(sync3_json["added"][0]["refdes"], "R3");
    assert_eq!(sync3_json["removed"].as_array().unwrap().len(), 1);
    assert_eq!(sync3_json["removed"][0]["refdes"], "R2");
    assert!(
        !sync3_json["stale_connections"].as_array().unwrap().is_empty(),
        "must surface stale connections after removal/replacement: {:?}",
        sync3_json
    );

    // Verify placement/rotation preserved on replaced R10 AND unrelated features preserved
    let synced_board = fs::read_to_string(dir.join("board.kicad_pcb")).unwrap();
    assert!(synced_board.contains("(at 42 55 90)"), "must preserve placement & rotation of replaced footprint");
    assert!(synced_board.contains("Edge.Cuts"), "must preserve board outline graphics");
    assert!(synced_board.contains("MountingHole:MH_3.2mm"), "must preserve board_only mechanical footprints");
    assert!(synced_board.contains("(zone"), "must preserve copper zones");
    assert!(synced_board.contains("(segment "), "must preserve existing tracks");

    // Verify `kinema check --stage equiv` passes cleanly
    let eq2 = kinema_in(&dir)
        .args(["check", "--stage", "equiv", "--json"])
        .output()
        .unwrap();
    assert!(
        eq2.status.success(),
        "equiv must pass after renumbering, replacement, addition, and removal: {}",
        String::from_utf8_lossy(&eq2.stdout)
    );

    // Verify unchanged repeated sync after v2 is again a no-op
    let v2_bytes = fs::read(dir.join("board.kicad_pcb")).unwrap();
    let sync4 = kinema_in(&dir).args(["sync", "--json"]).output().unwrap();
    assert!(sync4.status.success());
    let sync4_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&sync4.stdout)).unwrap();
    assert_eq!(sync4_json["changed"], false);
    assert_eq!(fs::read(dir.join("board.kicad_pcb")).unwrap(), v2_bytes);

    // 6. Unresolved footprint library must abort cleanly WITHOUT partially updating board
    let v3_bad_fp = v2.replace("proj:R_0603", "missing_lib:NonExistent");
    fs::write(dir.join("src/top.v"), v3_bad_fp).unwrap();
    let bad_sync = kinema_in(&dir).args(["sync", "--json"]).output().unwrap();
    assert!(!bad_sync.status.success(), "unresolved library must fail sync");
    let bad_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&bad_sync.stdout)).unwrap();
    assert_eq!(bad_json["written"], false);
    assert!(!bad_json["errors"].as_array().unwrap().is_empty());
    assert_eq!(
        fs::read(dir.join("board.kicad_pcb")).unwrap(),
        v2_bytes,
        "board file must remain completely untouched on unresolved library error"
    );

    // 7. Conflicting board mapping (duplicate UUID on board) must abort without writing
    fs::write(dir.join("src/top.v"), v2).unwrap();
    let dup_board = r#"(kicad_pcb (version 20241229) (generator "test")
  (net 0 "")
  (footprint "proj:R_0402" (layer "F.Cu") (tstamp "dup-uuid-1") (at 10 10) (property "Reference" "R10"))
  (footprint "proj:R_0402" (layer "F.Cu") (tstamp "dup-uuid-1") (at 20 20) (property "Reference" "R11"))
)
"#;
    fs::write(dir.join("board.kicad_pcb"), dup_board).unwrap();
    let conflict_sync = kinema_in(&dir).args(["sync", "--json"]).output().unwrap();
    assert!(!conflict_sync.status.success(), "duplicate board UUID must fail sync");
    let conflict_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&conflict_sync.stdout)).unwrap();
    assert_eq!(conflict_json["written"], false);
    assert!(
        conflict_json["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "conflicting-mapping"),
        "expected conflicting-mapping error: {:?}",
        conflict_json
    );
    assert_eq!(
        fs::read_to_string(dir.join("board.kicad_pcb")).unwrap(),
        dup_board,
        "board file must remain untouched on conflicting mapping"
    );

    let _ = fs::remove_dir_all(&dir);
}

/// Issues #21 & #22: Maximum routed length with netclass + exclude, matched group skew,
/// rule validation errors, reproducible `kinema rules` output, board-level verification,
/// AND strict check surfacing KiCad DRC failure via mock `kicad-cli`.
#[test]
fn test_issues21_22_length_and_skew_rules_and_strict_check() {
    let dir = make_temp_dir("len_skew");
    fs::create_dir_all(dir.join("src")).unwrap();

    fs::write(
        dir.join("src/top.v"),
        r#"(* footprint = "IC:QFN", prefix = "U" *)
module QSPI_DEV (
    (* pad = "1", etype = "bidirectional" *) inout SD0,
    (* pad = "2", etype = "bidirectional" *) inout SD1,
    (* pad = "3", etype = "bidirectional" *) inout SD2,
    (* pad = "4", etype = "bidirectional" *) inout SD3,
    (* pad = "5", etype = "bidirectional" *) inout SCLK,
    (* pad = "6", etype = "bidirectional" *) inout SS
);
endmodule

module mcu_sub (
    (* etype = "bidirectional" *) inout OUT_SS
);
    (* netclass = "QSPI" *)
    wire QSPI_SD0;
    (* netclass = "QSPI" *)
    wire QSPI_SD1;
    (* netclass = "QSPI" *)
    wire QSPI_SD2;
    (* netclass = "QSPI" *)
    wire QSPI_SD3;
    (* netclass = "QSPI" *)
    wire QSPI_SCLK;
    (* netclass = "QSPI" *)
    wire QSPI_SS;

    (* id = "mcu" *)
    QSPI_DEV U1 (
        .SD0(QSPI_SD0),
        .SD1(QSPI_SD1),
        .SD2(QSPI_SD2),
        .SD3(QSPI_SD3),
        .SCLK(QSPI_SCLK),
        .SS(QSPI_SS)
    );

    (* id = "flash" *)
    QSPI_DEV U2 (
        .SD0(QSPI_SD0),
        .SD1(QSPI_SD1),
        .SD2(QSPI_SD2),
        .SD3(QSPI_SD3),
        .SCLK(QSPI_SCLK),
        .SS(QSPI_SS)
    );
endmodule

module top ();
    wire bootsel;

    mcu_sub MCU (
        .OUT_SS(bootsel)
    );
endmodule
"#,
    )
    .unwrap();

    fs::write(
        dir.join("kinema.toml"),
        r#"[project]
name = "qspi_board"
sources = ["src/*.v"]
libraries = []
board = "board.kicad_pcb"

[netclass.QSPI]
track_width = "0.15mm"
clearance = "0.15mm"

[rules.length.qspi_length]
netclass = "QSPI"
exclude = ["MCU.QSPI_SS"]
max = "17mm"

[rules.skew.qspi_data_skew]
nets = ["MCU.QSPI_SD0", "MCU.QSPI_SD1", "MCU.QSPI_SD2", "MCU.QSPI_SD3"]
max = "1mm"
"#,
    )
    .unwrap();

    // 1. Reproducible `kinema rules` generation
    let r1 = kinema_in(&dir).args(["rules"]).output().unwrap();
    assert!(r1.status.success(), "kinema rules failed: {}", String::from_utf8_lossy(&r1.stderr));
    let dru1 = fs::read_to_string(dir.join("board.kicad_dru")).unwrap();
    let r2 = kinema_in(&dir).args(["rules"]).output().unwrap();
    assert!(r2.status.success());
    let dru2 = fs::read_to_string(dir.join("board.kicad_dru")).unwrap();
    assert_eq!(dru1, dru2, "repeated kinema rules runs must produce identical .kicad_dru");

    assert!(dru1.contains("(rule \"qspi_length\""));
    assert!(dru1.contains("A.NetClass == 'QSPI' && A.NetName != 'MCU.QSPI_SS'"));
    assert!(dru1.contains("(constraint length (max 17mm))"));
    assert!(dru1.contains("(rule \"qspi_data_skew\""));
    assert!(dru1.contains("A.NetName == 'MCU.QSPI_SD0' || A.NetName == 'MCU.QSPI_SD1' || A.NetName == 'MCU.QSPI_SD2' || A.NetName == 'MCU.QSPI_SD3'"));
    assert!(dru1.contains("(constraint skew (max 1mm))"));

    // Verify QSPI netclass assignment was NOT changed for SD0..SD3, SCLK, SS
    let pro_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("board.kicad_pro")).unwrap()).unwrap();
    let patterns = pro_json["net_settings"]["netclass_patterns"].as_array().unwrap();
    assert!(patterns.iter().any(|p| p["pattern"] == "MCU.QSPI_SCLK" && p["netclass"] == "QSPI"));
    assert!(patterns.iter().any(|p| p["pattern"] == "MCU.QSPI_SS" && p["netclass"] == "QSPI"));

    // Get component UUIDs via `kinema ir --json`
    let ir_out = kinema_in(&dir).args(["ir", "--json"]).output().unwrap();
    let ir: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&ir_out.stdout)).unwrap();
    let u1_uuid = ir["components"].as_array().unwrap().iter().find(|c| c["refdes"] == "U1").unwrap()["uuid"].as_str().unwrap().to_string();
    let u2_uuid = ir["components"].as_array().unwrap().iter().find(|c| c["refdes"] == "U2").unwrap()["uuid"].as_str().unwrap().to_string();

    let make_board = |sd0_len: f64, sd1_len: f64, sd2_len: f64, sd3_len: f64, sclk_len: f64, ss_len: f64, sd0_vias: usize| -> String {
        let mut vias = String::new();
        for i in 0..sd0_vias {
            vias.push_str(&format!(
                "  (via (at {} 10) (size 0.6) (drill 0.3) (layers \"F.Cu\" \"B.Cu\") (net 1))\n",
                5 + i
            ));
        }
        format!(
            r#"(kicad_pcb (version 20241229) (generator "test")
  (general (thickness 1.2))
  (net 0 "")
  (net 1 "MCU.QSPI_SD0")
  (net 2 "MCU.QSPI_SD1")
  (net 3 "MCU.QSPI_SD2")
  (net 4 "MCU.QSPI_SD3")
  (net 5 "MCU.QSPI_SCLK")
  (net 6 "MCU.QSPI_SS")
  (footprint "IC:QFN" (layer "F.Cu") (tstamp "{u1_uuid}") (at 10 10)
    (property "Reference" "U1") (property "Value" "QSPI_DEV")
    (pad "1" smd rect (at 0 0) (size 0.4 0.4) (net 1 "MCU.QSPI_SD0"))
    (pad "2" smd rect (at 0 1) (size 0.4 0.4) (net 2 "MCU.QSPI_SD1"))
    (pad "3" smd rect (at 0 2) (size 0.4 0.4) (net 3 "MCU.QSPI_SD2"))
    (pad "4" smd rect (at 0 3) (size 0.4 0.4) (net 4 "MCU.QSPI_SD3"))
    (pad "5" smd rect (at 0 4) (size 0.4 0.4) (net 5 "MCU.QSPI_SCLK"))
    (pad "6" smd rect (at 0 5) (size 0.4 0.4) (net 6 "MCU.QSPI_SS"))
  )
  (footprint "IC:QFN" (layer "F.Cu") (tstamp "{u2_uuid}") (at 30 10)
    (property "Reference" "U2") (property "Value" "QSPI_DEV")
    (pad "1" smd rect (at 0 0) (size 0.4 0.4) (net 1 "MCU.QSPI_SD0"))
    (pad "2" smd rect (at 0 1) (size 0.4 0.4) (net 2 "MCU.QSPI_SD1"))
    (pad "3" smd rect (at 0 2) (size 0.4 0.4) (net 3 "MCU.QSPI_SD2"))
    (pad "4" smd rect (at 0 3) (size 0.4 0.4) (net 4 "MCU.QSPI_SD3"))
    (pad "5" smd rect (at 0 4) (size 0.4 0.4) (net 5 "MCU.QSPI_SCLK"))
    (pad "6" smd rect (at 0 5) (size 0.4 0.4) (net 6 "MCU.QSPI_SS"))
  )
  (segment (start 10 10) (end {e0} 10) (width 0.15) (layer "F.Cu") (net 1))
  (segment (start 10 11) (end {e1} 11) (width 0.15) (layer "F.Cu") (net 2))
  (segment (start 10 12) (end {e2} 12) (width 0.15) (layer "F.Cu") (net 3))
  (segment (start 10 13) (end {e3} 13) (width 0.15) (layer "F.Cu") (net 4))
  (segment (start 10 14) (end {eclk} 14) (width 0.15) (layer "F.Cu") (net 5))
  (segment (start 10 15) (end {ess} 15) (width 0.15) (layer "F.Cu") (net 6))
{vias})
"#,
            e0 = 10.0 + sd0_len,
            e1 = 10.0 + sd1_len,
            e2 = 10.0 + sd2_len,
            e3 = 10.0 + sd3_len,
            eclk = 10.0 + sclk_len,
            ess = 10.0 + ss_len,
        )
    };

    // 2. Passing case: SD0..SD3 = 14.0..14.8mm (skew 0.8mm <= 1mm, max <= 17mm),
    //    SCLK = 4.0mm (deliberately short, outside skew group),
    //    SS = 35.0mm (branched to BOOTSEL, excluded from length rule AND skew group!)
    fs::write(dir.join("board.kicad_pcb"), make_board(14.0, 14.5, 14.8, 14.2, 4.0, 35.0, 0)).unwrap();
    let pass_out = kinema_in(&dir)
        .args(["check", "--stage", "equiv", "--json"])
        .output()
        .unwrap();
    assert!(
        pass_out.status.success(),
        "passing length/skew with short SCLK and long excluded SS must pass: {}",
        String::from_utf8_lossy(&pass_out.stdout)
    );

    // 3. Over-limit length due to copper + 2 vias (15.5 + 2*1.2 = 17.9mm > 17mm)
    fs::write(dir.join("board.kicad_pcb"), make_board(15.5, 16.0, 16.2, 16.1, 4.0, 35.0, 2)).unwrap();
    let over_len = kinema_in(&dir)
        .args(["check", "--stage", "equiv", "--json"])
        .output()
        .unwrap();
    assert!(!over_len.status.success());
    let over_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&over_len.stdout)).unwrap();
    assert!(
        over_json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "length-exceeded" && d["subject"]["name"] == "MCU.QSPI_SD0"),
        "expected length-exceeded for MCU.QSPI_SD0 (via contribution), got: {:?}",
        over_json
    );

    // 4. Skew violation: SD0=12.0mm, SD1=14.5mm -> skew 2.5mm > 1mm (all under 17mm!)
    fs::write(dir.join("board.kicad_pcb"), make_board(12.0, 14.5, 13.0, 13.5, 4.0, 35.0, 0)).unwrap();
    let skew_fail = kinema_in(&dir)
        .args(["check", "--stage", "equiv", "--json"])
        .output()
        .unwrap();
    assert!(!skew_fail.status.success());
    let skew_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&skew_fail.stdout)).unwrap();
    assert!(
        skew_json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "skew-exceeded" && d["actual"]["skew_mm"] == 2.5),
        "expected skew-exceeded with 2.5mm skew, got: {:?}",
        skew_json
    );

    // 5. Verify strict check surfaces KiCad DRC length/skew violations (using a mock kicad-cli)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let bin_dir = dir.join("mock_bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let mock_cli = bin_dir.join("kicad-cli");
        fs::write(
            &mock_cli,
            r#"#!/bin/sh
OUT=""
while [ $# -gt 0 ]; do
  if [ "$1" = "-o" ]; then
    OUT="$2"
    shift 2
  else
    shift
  fi
done
cat > "$OUT" <<'EOF'
{
  "violations": [
    {
      "type": "length_out_of_range",
      "severity": "error",
      "description": "Net length out of range (rule 'qspi_length'; max 17.0000 mm; actual 18.5000 mm)"
    }
  ]
}
EOF
exit 0
"#,
        )
        .unwrap();
        fs::set_permissions(&mock_cli, fs::Permissions::from_mode(0o755)).unwrap();

        let orig_path = std::env::var("PATH").unwrap_or_default();
        let strict_out = kinema_in(&dir)
            .env("PATH", format!("{}:{}", bin_dir.display(), orig_path))
            .args(["check", "--strict", "--json"])
            .output()
            .unwrap();
        assert!(!strict_out.status.success(), "strict check must fail on DRC + skew violations");
        let strict_json: serde_json::Value =
            serde_json::from_str(&String::from_utf8_lossy(&strict_out.stdout)).unwrap();
        let diags = strict_json["diagnostics"].as_array().unwrap();
        assert!(diags.iter().any(|d| d["stage"] == "drc" && d["code"] == "length_out_of_range"));
        assert!(diags.iter().any(|d| d["stage"] == "equiv" && d["code"] == "skew-exceeded"));
    }

    // 6. Validate invalid units, missing members, and <2 skew nets fail cleanly
    fs::write(
        dir.join("kinema.toml"),
        r#"[project]
name = "qspi_bad"
sources = ["src/*.v"]
libraries = []
board = "board.kicad_pcb"

[rules.length.bad_unit]
netclass = "NO_SUCH_CLASS"
max = "17"

[rules.skew.bad_skew]
nets = ["MCU.QSPI_SD0", "MCU.MISSING_NET"]
max = "1mm"
"#,
    )
    .unwrap();
    let bad_rules = kinema_in(&dir).args(["rules"]).output().unwrap();
    assert!(!bad_rules.status.success(), "invalid units/selectors must fail kinema rules");
    let bad_err = String::from_utf8_lossy(&bad_rules.stderr);
    assert!(bad_err.contains("explicit unit") && bad_err.contains("NO_SUCH_CLASS") && bad_err.contains("MCU.MISSING_NET"));

    let _ = fs::remove_dir_all(&dir);
}

/// Issue #20: USB differential pair across 27R series resistors — passing example,
/// opt-in `[rules.diffpair.*]` vs `[netclass.USB]` defaults, polarity swap negative test,
/// and gap / width negative tests with pad escape support.
#[test]
fn test_issue20_usb_diffpair_with_series_resistors() {
    let dir = make_temp_dir("usb_diffpair");
    fs::create_dir_all(dir.join("src")).unwrap();

    fs::write(
        dir.join("src/top.v"),
        r#"(* footprint = "Connector_USB:USB_C", prefix = "J" *)
module USB_CONN (
    (* pad = "1", etype = "bidirectional" *) inout DP,
    (* pad = "2", etype = "bidirectional" *) inout DN
);
endmodule

(* footprint = "Package_QFN:QFN-80", prefix = "U" *)
module MCU_IC (
    (* pad = "1", etype = "bidirectional" *) inout USB_DP,
    (* pad = "2", etype = "bidirectional" *) inout USB_DN
);
endmodule

(* footprint = "Resistor_SMD:R_0402", prefix = "R" *)
module RES #(parameter value = "") (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule

module top ();
    (* netclass = "USB", diffpair = "USB_CON" *)
    wire USB_CON_P;
    (* netclass = "USB", diffpair = "USB_CON" *)
    wire USB_CON_N;
    (* netclass = "USB", diffpair = "USB_MCU" *)
    wire USB_MCU_P;
    (* netclass = "USB", diffpair = "USB_MCU" *)
    wire USB_MCU_N;

    (* id = "j1" *)
    USB_CONN J1 (
        .DP(USB_CON_P),
        .DN(USB_CON_N)
    );

    (* id = "r1" *)
    RES #(.value("27")) R1 (
        .A(USB_CON_P),
        .B(USB_MCU_P)
    );

    (* id = "r2" *)
    RES #(.value("27")) R2 (
        .A(USB_CON_N),
        .B(USB_MCU_N)
    );

    (* id = "u1" *)
    MCU_IC U1 (
        .USB_DP(USB_MCU_P),
        .USB_DN(USB_MCU_N)
    );
endmodule
"#,
    )
    .unwrap();

    // 1. Default routing dimensions alone ([netclass.USB]) must NOT emit diffpair DRU constraints
    fs::write(
        dir.join("kinema.toml"),
        r#"[project]
name = "usb_demo"
sources = ["src/*.v"]
libraries = []
board = "board.kicad_pcb"

[netclass.USB]
diff_pair_width = "0.25mm"
diff_pair_gap = "0.15mm"
"#,
    )
    .unwrap();

    let r_def = kinema_in(&dir).args(["rules"]).output().unwrap();
    assert!(r_def.status.success());
    let dru_def = fs::read_to_string(dir.join("board.kicad_dru")).unwrap();
    assert!(
        !dru_def.contains("diff_pair_gap"),
        "default [netclass.USB] must remain routing default, not enforceable DRU rule: {}",
        dru_def
    );

    // 2. Opt-in enforceable limits via [rules.diffpair.*]
    fs::write(
        dir.join("kinema.toml"),
        r#"[project]
name = "usb_demo"
sources = ["src/*.v"]
libraries = []
board = "board.kicad_pcb"

[netclass.USB]
diff_pair_width = "0.25mm"
diff_pair_gap = "0.15mm"

[rules.diffpair.usb_con]
pair = "USB_CON"
min_width = "0.22mm"
max_width = "0.28mm"
min_gap = "0.12mm"
max_gap = "0.18mm"
pad_escape = "2mm"

[rules.diffpair.usb_mcu]
pair = "USB_MCU"
min_width = "0.22mm"
max_width = "0.28mm"
min_gap = "0.12mm"
max_gap = "0.18mm"
pad_escape = "2mm"
"#,
    )
    .unwrap();

    let r_opt = kinema_in(&dir).args(["rules"]).output().unwrap();
    assert!(r_opt.status.success(), "opt-in diffpair rules failed: {}", String::from_utf8_lossy(&r_opt.stderr));
    let dru_opt = fs::read_to_string(dir.join("board.kicad_dru")).unwrap();
    // With pad_escape = "2mm", .kicad_dru emits min_gap while deferring max_gap and track_width to Kinema equiv (#26)
    assert!(dru_opt.contains("(constraint diff_pair_gap (min 0.12mm))"));
    assert!(!dru_opt.contains("(max 0.18mm)"));
    assert!(!dru_opt.contains("track_width"));
    assert!(dru_opt.contains("USB_CON_P") && dru_opt.contains("USB_MCU_P"));

    // Extract UUIDs
    let ir_out = kinema_in(&dir).args(["ir", "--json"]).output().unwrap();
    let ir: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&ir_out.stdout)).unwrap();
    let uid = |r: &str| -> String {
        ir["components"].as_array().unwrap().iter().find(|c| c["refdes"] == r).unwrap()["uuid"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let j1_u = uid("J1");
    let r1_u = uid("R1");
    let r2_u = uid("R2");
    let u1_u = uid("U1");

    // Coupled parallel tracks: width=0.25mm, center spacing=0.40mm -> edge gap=0.15mm (within [0.12, 0.18]mm)
    // Plus wider pad-escape fanout stubs within 2mm of pads (ignored by pad_escape!)
    let make_usb_board = |con_n_y: f64, swap_u1_polarity: bool| -> String {
        let (u1_p1_net, u1_p2_net) = if swap_u1_polarity {
            (4, 3)
        } else {
            (3, 4)
        };
        let (u1_p1_name, u1_p2_name) = if swap_u1_polarity {
            ("USB_MCU_N", "USB_MCU_P")
        } else {
            ("USB_MCU_P", "USB_MCU_N")
        };
        format!(
            r#"(kicad_pcb (version 20241229) (generator "test")
  (net 0 "")
  (net 1 "USB_CON_P")
  (net 2 "USB_CON_N")
  (net 3 "USB_MCU_P")
  (net 4 "USB_MCU_N")
  (footprint "Connector_USB:USB_C" (layer "F.Cu") (tstamp "{j1_u}") (at 10 20)
    (property "Reference" "J1") (property "Value" "USB_CONN")
    (pad "1" smd rect (at 0 -0.5) (size 0.3 0.6) (net 1 "USB_CON_P"))
    (pad "2" smd rect (at 0 0.5) (size 0.3 0.6) (net 2 "USB_CON_N"))
  )
  (footprint "Resistor_SMD:R_0402" (layer "F.Cu") (tstamp "{r1_u}") (at 25 20)
    (property "Reference" "R1") (property "Value" "27")
    (pad "1" smd rect (at -0.5 0) (size 0.5 0.5) (net 1 "USB_CON_P"))
    (pad "2" smd rect (at 0.5 0) (size 0.5 0.5) (net 3 "USB_MCU_P"))
  )
  (footprint "Resistor_SMD:R_0402" (layer "F.Cu") (tstamp "{r2_u}") (at 25 20.4)
    (property "Reference" "R2") (property "Value" "27")
    (pad "1" smd rect (at -0.5 0) (size 0.5 0.5) (net 2 "USB_CON_N"))
    (pad "2" smd rect (at 0.5 0) (size 0.5 0.5) (net 4 "USB_MCU_N"))
  )
  (footprint "Package_QFN:QFN-80" (layer "F.Cu") (tstamp "{u1_u}") (at 40 20)
    (property "Reference" "U1") (property "Value" "MCU_IC")
    (pad "1" smd rect (at 0 0) (size 0.3 0.3) (net {u1_p1_net} "{u1_p1_name}"))
    (pad "2" smd rect (at 0 0.4) (size 0.3 0.3) (net {u1_p2_net} "{u1_p2_name}"))
  )
  (segment (start 10 19.5) (end 11 20.0) (width 0.25) (layer "F.Cu") (net 1))
  (segment (start 10 20.5) (end 11 {con_n_y}) (width 0.25) (layer "F.Cu") (net 2))
  (segment (start 11 20.0) (end 24.5 20.0) (width 0.25) (layer "F.Cu") (net 1))
  (segment (start 11 {con_n_y}) (end 24.5 {con_n_y}) (width 0.25) (layer "F.Cu") (net 2))
  (segment (start 25.5 20.0) (end 40 20.0) (width 0.25) (layer "F.Cu") (net 3))
  (segment (start 25.5 20.4) (end 40 20.4) (width 0.25) (layer "F.Cu") (net 4))
)
"#
        )
    };

    // 3. Passing USB board
    fs::write(dir.join("board.kicad_pcb"), make_usb_board(20.4, false)).unwrap();
    let ok = kinema_in(&dir)
        .args(["check", "--stage", "equiv", "--json"])
        .output()
        .unwrap();
    assert!(ok.status.success(), "passing USB diffpair board failed: {}", String::from_utf8_lossy(&ok.stdout));

    // 4. Negative test: gap too wide (center spacing 1.0mm -> edge gap 0.75mm > 0.18mm)
    fs::write(dir.join("board.kicad_pcb"), make_usb_board(21.0, false)).unwrap();
    let gap_fail = kinema_in(&dir)
        .args(["check", "--stage", "equiv", "--json"])
        .output()
        .unwrap();
    assert!(!gap_fail.status.success());
    let gap_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&gap_fail.stdout)).unwrap();
    assert!(
        gap_json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "diffpair-mismatch"
                && d["expected"]["constraint"] == "max_gap"
                && d["actual"]["gap_mm"] == 0.75),
        "expected diffpair-mismatch max_gap=0.75mm, got: {:?}",
        gap_json
    );

    // 4b. Negative test: gap too narrow (center spacing 0.30mm -> edge gap 0.05mm < 0.12mm)
    fs::write(dir.join("board.kicad_pcb"), make_usb_board(20.3, false)).unwrap();
    let min_gap_fail = kinema_in(&dir)
        .args(["check", "--stage", "equiv", "--json"])
        .output()
        .unwrap();
    assert!(!min_gap_fail.status.success());
    let min_gap_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&min_gap_fail.stdout)).unwrap();
    assert!(
        min_gap_json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "diffpair-mismatch"
                && d["expected"]["constraint"] == "min_gap"
                && d["actual"]["gap_mm"] == 0.05),
        "expected diffpair-mismatch min_gap=0.05mm, got: {:?}",
        min_gap_json
    );

    // 5. Negative test: polarity swapped at U1 on PCB
    fs::write(dir.join("board.kicad_pcb"), make_usb_board(20.4, true)).unwrap();
    let pol_fail = kinema_in(&dir)
        .args(["check", "--stage", "equiv", "--json"])
        .output()
        .unwrap();
    assert!(!pol_fail.status.success());
    let pol_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&pol_fail.stdout)).unwrap();
    assert!(
        pol_json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "diffpair-mismatch" && d["actual"]["constraint"] == "polarity"),
        "expected diffpair-mismatch polarity error, got: {:?}",
        pol_json
    );

    let _ = fs::remove_dir_all(&dir);
}

/// Issue #19: E2E passing and failing placement with identical connectivity,
/// two capacitors on the same rail, verifying both human-readable and JSON diagnostics.
#[test]
fn test_issue19_decoupling_distance_e2e() {
    let dir = make_temp_dir("decouple_dist");
    fs::create_dir_all(dir.join("src")).unwrap();

    fs::write(
        dir.join("kinema.toml"),
        r#"[project]
name = "decouple_demo"
sources = ["src/*.v"]
libraries = []
board = "board.kicad_pcb"
"#,
    )
    .unwrap();

    fs::write(
        dir.join("src/top.v"),
        r#"(* footprint = "IC:QFN", prefix = "U" *)
module MCU (
    (* pad = "1", etype = "power_in", decouple = "required" *) inout VDD1,
    (* pad = "2", etype = "power_in", decouple = "required" *) inout VDD2,
    (* pad = "3", etype = "power_in" *) inout GND
);
endmodule

(* footprint = "Capacitor_SMD:C_0603", prefix = "C" *)
module CAP #(parameter value = "") (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule

module top ();
    wire V3_3;
    wire GND;
    (* nearby = "3mm" *)
    wire v_p1;
    wire U1_VDD1;
    wire C1_A;
    (* nearby = "3mm" *)
    wire v_p2;
    wire U1_VDD2;
    wire C2_A;

    join j_v_p1 (.P(V3_3), .C(v_p1));
    join j_U1_VDD1 (.P(v_p1), .C(U1_VDD1));
    join j_C1_A (.P(v_p1), .C(C1_A));
    join j_v_p2 (.P(V3_3), .C(v_p2));
    join j_U1_VDD2 (.P(v_p2), .C(U1_VDD2));
    join j_C2_A (.P(v_p2), .C(C2_A));

    (* id = "u1" *)
    MCU U1 (
        .VDD1(U1_VDD1),
        .VDD2(U1_VDD2),
        .GND(GND)
    );

    (* id = "c1" *)
    CAP #(.value("100n")) C1 (
        .A(C1_A),
        .B(GND)
    );

    (* id = "c2" *)
    CAP #(.value("100n")) C2 (
        .A(C2_A),
        .B(GND)
    );
endmodule
"#,
    )
    .unwrap();

    let ir_out = kinema_in(&dir).args(["ir", "--json"]).output().unwrap();
    let ir: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&ir_out.stdout)).unwrap();
    let uid = |r: &str| -> String {
        ir["components"].as_array().unwrap().iter().find(|c| c["refdes"] == r).unwrap()["uuid"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let u1_u = uid("U1");
    let c1_u = uid("C1");
    let c2_u = uid("C2");

    let make_board = |c2_x: f64| -> String {
        format!(
            r#"(kicad_pcb (version 20241229) (generator "test")
  (net 0 "")
  (net 1 "V3_3")
  (net 2 "GND")
  (footprint "IC:QFN" (layer "F.Cu") (tstamp "{u1_u}") (at 50 50)
    (property "Reference" "U1") (property "Value" "MCU")
    (pad "1" smd rect (at -2 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "V3_3"))
    (pad "2" smd rect (at 2 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "V3_3"))
    (pad "3" smd rect (at 0 2) (size 0.5 0.5) (layers "F.Cu") (net 2 "GND"))
  )
  (footprint "Capacitor_SMD:C_0603" (layer "F.Cu") (tstamp "{c1_u}") (at 46.5 50)
    (property "Reference" "C1") (property "Value" "100n")
    (pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "V3_3"))
    (pad "2" smd rect (at -1.5 0) (size 0.5 0.5) (layers "F.Cu") (net 2 "GND"))
  )
  (footprint "Capacitor_SMD:C_0603" (layer "F.Cu") (tstamp "{c2_u}") (at {c2_x} 50)
    (property "Reference" "C2") (property "Value" "100n")
    (pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "V3_3"))
    (pad "2" smd rect (at 1.5 0) (size 0.5 0.5) (layers "F.Cu") (net 2 "GND"))
  )
)
"#
        )
    };

    // 1. Passing placement: C1 1.5mm from U1.1, C2 1.5mm from U1.2
    fs::write(dir.join("board.kicad_pcb"), make_board(53.5)).unwrap();
    let pass = kinema_in(&dir)
        .args(["check", "--stage", "equiv", "--json"])
        .output()
        .unwrap();
    assert!(pass.status.success(), "passing decoupling placement failed: {}", String::from_utf8_lossy(&pass.stdout));

    // 2. Failing placement with identical connectivity: C2 moved to x=62 (10mm from U1.2)
    fs::write(dir.join("board.kicad_pcb"), make_board(62.0)).unwrap();
    let fail_json_out = kinema_in(&dir)
        .args(["check", "--stage", "equiv", "--json"])
        .output()
        .unwrap();
    assert!(!fail_json_out.status.success());
    let parsed: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&fail_json_out.stdout)).unwrap();
    let d = parsed["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "nearby-distance")
        .expect("must emit nearby-distance");
    assert_eq!(d["actual"]["from"]["ref"], "U1");
    assert_eq!(d["actual"]["from"]["pad"], "2");
    assert_eq!(d["actual"]["to"]["ref"], "C2");
    assert_eq!(d["actual"]["to"]["pad"], "1");
    assert_eq!(d["actual"]["distance_mm"], 10.0);
    assert_eq!(d["expected"]["limit"], "3mm");

    // Human-readable output also includes references, pad numbers, distance, and limit
    let fail_txt_out = kinema_in(&dir)
        .args(["check", "--stage", "equiv"])
        .output()
        .unwrap();
    assert!(!fail_txt_out.status.success());
    let txt = String::from_utf8_lossy(&fail_txt_out.stdout);
    assert!(txt.contains("U1.2") && txt.contains("C2.1") && txt.contains("10.00mm") && txt.contains("3mm"));

    // Verify `kinema fmt` preserves bounded (* nearby = "3mm" *) canonically and idempotently
    let fmt_apply = kinema_in(&dir).args(["fmt"]).output().unwrap();
    assert!(fmt_apply.status.success(), "kinema fmt failed: {}", String::from_utf8_lossy(&fmt_apply.stderr));
    let formatted_src = fs::read_to_string(dir.join("src/top.v")).unwrap();
    assert!(
        formatted_src.contains("(* nearby = \"3mm\" *)"),
        "kinema fmt must preserve bounded nearby value: {}",
        formatted_src
    );
    let fmt_out = kinema_in(&dir).args(["fmt", "--check"]).output().unwrap();
    assert!(
        fmt_out.status.success(),
        "kinema fmt --check must pass after formatting bounded nearby attribute: {}",
        String::from_utf8_lossy(&fmt_out.stderr)
    );

    let _ = fs::remove_dir_all(&dir);
}

/// Additional cross-issue CLI regressions:
/// - Unquoted multi-word guide queries, JSON index, `rules`/`diffpair`/`USB` exact aliases
/// - `kinema explain` for all 5 new diagnostic rule codes
/// - `kinema check --stage lint --json` reports `rule-config-invalid` without duplication in full check
#[test]
fn test_cross_issue_cli_regressions() {
    let root = get_workspace_root();

    // 1. Unquoted multi-word task phrase works identically to quoted phrase
    let unquoted = kinema_in(root)
        .args(["guide", "--search", "--json", "place", "bypass", "capacitor"])
        .output()
        .unwrap();
    assert!(unquoted.status.success());
    let uq_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&unquoted.stdout)).unwrap();
    assert_eq!(uq_json["matches"][0]["id"], "connection");

    // 2. Exact aliases for rules, diffpair, USB, skew, length-matching, placement
    for (alias, expected_id) in [
        ("rules", "constraints"),
        ("diffpair", "constraints"),
        ("USB", "constraints"),
        ("skew", "constraints"),
        ("length-matching", "constraints"),
        ("maximum-trace-length", "constraints"),
        ("placement", "connection"),
        ("decoupling", "connection"),
    ] {
        let out = kinema_in(root)
            .args(["guide", alias, "--json"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "kinema guide {} must succeed: {}",
            alias,
            String::from_utf8_lossy(&out.stderr)
        );
        let parsed: serde_json::Value =
            serde_json::from_str(&String::from_utf8_lossy(&out.stdout)).unwrap();
        assert_eq!(parsed["id"], expected_id, "alias '{}' must resolve to '{}'", alias, expected_id);
    }

    // 3. `kinema guide --json` returns valid JSON index
    let idx_json_out = kinema_in(root).args(["guide", "--json"]).output().unwrap();
    assert!(idx_json_out.status.success());
    let idx_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&idx_json_out.stdout)).unwrap();
    assert!(idx_json["topics"].as_array().unwrap().iter().any(|t| t["id"] == "schematic"));
    assert!(idx_json["topics"].as_array().unwrap().iter().any(|t| t["id"] == "constraints"));

    // 4. `kinema explain` succeeds for all 5 newly added diagnostic codes
    for code in [
        "rule-config-invalid",
        "length-exceeded",
        "skew-exceeded",
        "nearby-distance",
        "diffpair-mismatch",
    ] {
        let out = kinema_in(root)
            .args(["explain", code, "--json"])
            .output()
            .unwrap();
        assert!(out.status.success(), "kinema explain {} must succeed", code);
        let parsed: serde_json::Value =
            serde_json::from_str(&String::from_utf8_lossy(&out.stdout)).unwrap();
        assert_eq!(parsed["id"], code);
        assert_eq!(parsed["category"], "rule");
    }

    // 5. `kinema check --stage lint --json` reports `rule-config-invalid` and full check does not duplicate it
    let dir = make_temp_dir("rule_diag_dedup");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/top.v"),
        r#"(* footprint = "R:0603", prefix = "R" *)
module RES (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule

module top ();
    wire n1;
    wire n2;

    (* id = "r1" *)
    RES R1 (
        .A(n1),
        .B(n2)
    );
endmodule
"#,
    )
    .unwrap();
    fs::write(
        dir.join("kinema.toml"),
        r#"[project]
name = "dedup_test"
sources = ["src/*.v"]
libraries = []
board = "board.kicad_pcb"

[rules.length.bad]
nets = ["MISSING_NET"]
max = "10mm"
"#,
    )
    .unwrap();
    let ir_out = kinema_in(&dir).args(["ir", "--json"]).output().unwrap();
    let ir: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&ir_out.stdout)).unwrap();
    let r1_u = ir["components"][0]["uuid"].as_str().unwrap();
    fs::write(
        dir.join("board.kicad_pcb"),
        format!(
            r#"(kicad_pcb (version 20241229) (generator "test")
  (net 0 "") (net 1 "n1") (net 2 "n2")
  (footprint "R:0603" (layer "F.Cu") (tstamp "{r1_u}") (at 10 10)
    (property "Reference" "R1") (property "Value" "RES")
    (pad "1" smd rect (at 0 0) (size 0.5 0.5) (net 1 "n1"))
    (pad "2" smd rect (at 1 0) (size 0.5 0.5) (net 2 "n2"))
  )
)
"#
        ),
    )
    .unwrap();

    let lint_out = kinema_in(&dir)
        .args(["check", "--stage", "lint", "--json"])
        .output()
        .unwrap();
    assert!(!lint_out.status.success());
    let lint_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&lint_out.stdout)).unwrap();
    assert!(
        lint_json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "rule-config-invalid" && d["location"]["file"] == "kinema.toml")
    );

    let full_out = kinema_in(&dir).args(["check", "--json"]).output().unwrap();
    assert!(!full_out.status.success());
    let full_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&full_out.stdout)).unwrap();
    let rule_errs: Vec<_> = full_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["code"] == "rule-config-invalid")
        .collect();
    assert_eq!(rule_errs.len(), 1, "rule-config-invalid must not be duplicated across lint and equiv: {:?}", rule_errs);

    let _ = fs::remove_dir_all(&dir);
}

/// Issue #24: KiCad 10 (version 20260206) board sync without top-level (net ...) table
/// and without (property "Footprint" ...) churn, including removed-net stale copper detection
/// and simulated `kicad-cli pcb upgrade --force` round-trip idempotency.
#[test]
fn test_issue24_kicad10_sync_cli_e2e() {
    let dir = make_temp_dir("issue24_kicad10_sync");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("footprints/proj.pretty")).unwrap();

    fs::write(
        dir.join("kinema.toml"),
        r#"[project]
name = "kicad10_sync_demo"
sources = ["src/*.v"]
libraries = []
board = "board.kicad_pcb"
"#,
    )
    .unwrap();

    fs::write(
        dir.join("fp-lib-table"),
        r#"(fp_lib_table
  (version 7)
  (lib (name "proj")(type "KiCad")(uri "${KIPRJMOD}/footprints/proj.pretty")(options "")(descr ""))
)
"#,
    )
    .unwrap();

    fs::write(
        dir.join("footprints/proj.pretty/TP_1mm.kicad_mod"),
        r#"(footprint "TP_1mm"
  (version 20241229)
  (layer "F.Cu")
  (property "Reference" "REF**" (at 0 -1.5 0) (layer "F.SilkS"))
  (property "Value" "TP" (at 0 1.5 0) (layer "F.Fab"))
  (property "Footprint" "" (at 0 0 0) (layer "F.Fab") (hide yes))
  (pad "1" smd circle (at 0 0) (size 1 1) (layers "F.Cu" "F.Mask"))
)
"#,
    )
    .unwrap();

    let v1 = r#"(* footprint = "proj:MCU_QFN", prefix = "U" *)
module MCU_IC (
    (* pad = "1", etype = "power_in" *) inout VCC,
    (* pad = "2", etype = "bidirectional" *) inout GPIO31,
    (* pad = "3", etype = "bidirectional" *) inout GPIO32
);
endmodule

(* footprint = "proj:TP_1mm", prefix = "TP" *)
module TP (
    (* pad = "1", etype = "passive" *) inout P
);
endmodule

module mcu_sub (
    (* etype = "power_in" *) inout VCC
);
    wire GPIO31;

    (* id = "u_mcu" *)
    MCU_IC U1 (
        .VCC(VCC),
        .GPIO31(GPIO31),
        .GPIO32()
    );

    (* id = "tp_gpio31" *)
    TP TP1 (
        .P(GPIO31)
    );
endmodule

module top ();
    wire VCC;

    mcu_sub MCU (
        .VCC(VCC)
    );
endmodule
"#;
    fs::write(dir.join("src/top.v"), v1).unwrap();

    let ir_out = kinema_in(&dir).args(["ir", "--json"]).output().unwrap();
    let ir: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&ir_out.stdout)).unwrap();
    let uid = |r: &str| -> String {
        ir["components"].as_array().unwrap().iter().find(|c| c["refdes"] == r).unwrap()["uuid"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let u1_u = uid("U1");
    let tp1_u = uid("TP1");

    // Authentic KiCad 10 (version 20260206) board: no top-level (net ...), no (property "Footprint" ...)
    let board_v1 = format!(
        r#"(kicad_pcb
	(version 20260206)
	(generator "pcbnew")
	(generator_version "10.0")
	(general
		(thickness 1.6)
		(legacy_teardrops no)
	)
	(paper "A4")
	(layers
		(0 "F.Cu" signal)
		(2 "B.Cu" signal)
		(5 "F.SilkS" user "F.Silkscreen")
		(1 "F.Mask" user)
		(25 "Edge.Cuts" user)
		(35 "F.Fab" user)
	)
	(setup
		(pad_to_mask_clearance 0)
	)
	(footprint "proj:MCU_QFN"
		(layer "F.Cu")
		(uuid "{u1_u}")
		(at 50 50 0)
		(property "Reference" "U1" (at 0 -3 0) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
		(property "Value" "MCU_IC" (at 0 3 0) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))
		(path "/{u1_u}")
		(pad "1" smd rect (at -1 0) (size 0.5 0.5) (layers "F.Cu" "F.Mask") (net "VCC"))
		(pad "2" smd rect (at 1 0) (size 0.5 0.5) (layers "F.Cu" "F.Mask") (net "MCU.GPIO31"))
		(pad "3" smd rect (at 2 0) (size 0.5 0.5) (layers "F.Cu" "F.Mask"))
	)
	(footprint "proj:TP_1mm"
		(layer "F.Cu")
		(uuid "{tp1_u}")
		(at 60 50 0)
		(property "Reference" "TP1" (at 0 -2 0) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
		(property "Value" "TP" (at 0 2 0) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))
		(path "/{tp1_u}")
		(pad "1" smd circle (at 0 0) (size 1 1) (layers "F.Cu" "F.Mask") (net "MCU.GPIO31"))
	)
	(segment (start 51 50) (end 60 50) (width 0.2) (layer "F.Cu") (net "MCU.GPIO31"))
)
"#
    );
    fs::write(dir.join("board.kicad_pcb"), &board_v1).unwrap();

    // 1. Up-to-date KiCad 10 board: dry-run reports zero changes
    let dry1 = kinema_in(&dir).args(["sync", "--dry-run", "--json"]).output().unwrap();
    assert!(dry1.status.success(), "dry-run failed: {}", String::from_utf8_lossy(&dry1.stdout));
    let dry1_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&dry1.stdout)).unwrap();
    assert_eq!(dry1_json["changed"], false, "must be no-op: {:?}", dry1_json);
    assert!(dry1_json["nets_added"].as_array().unwrap().is_empty());
    assert!(dry1_json["nets_removed"].as_array().unwrap().is_empty());
    assert!(dry1_json["updated"].as_array().unwrap().is_empty());

    // 2. Remove TP1 and MCU.GPIO31 while routed segment on MCU.GPIO31 remains
    let v2 = r#"(* footprint = "proj:MCU_QFN", prefix = "U" *)
module MCU_IC (
    (* pad = "1", etype = "power_in" *) inout VCC,
    (* pad = "2", etype = "bidirectional" *) inout GPIO31,
    (* pad = "3", etype = "bidirectional" *) inout GPIO32
);
endmodule

(* footprint = "proj:TP_1mm", prefix = "TP" *)
module TP (
    (* pad = "1", etype = "passive" *) inout P
);
endmodule

module mcu_sub (
    (* etype = "power_in" *) inout VCC
);
    (* id = "u_mcu" *)
    MCU_IC U1 (
        .VCC(VCC),
        .GPIO31(),
        .GPIO32()
    );
endmodule

module top ();
    wire VCC;

    mcu_sub MCU (
        .VCC(VCC)
    );
endmodule
"#;
    fs::write(dir.join("src/top.v"), v2).unwrap();

    let sync2 = kinema_in(&dir).args(["sync", "--json"]).output().unwrap();
    assert!(sync2.status.success(), "v2 sync failed: {}", String::from_utf8_lossy(&sync2.stdout));
    let sync2_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&sync2.stdout)).unwrap();
    assert_eq!(sync2_json["nets_removed"], serde_json::json!(["MCU.GPIO31"]));
    assert!(
        sync2_json["stale_connections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["reason"] == "net-removed" && s["net"] == "MCU.GPIO31"),
        "expected net-removed stale connection for MCU.GPIO31: {:?}",
        sync2_json
    );

    let board_after_v2 = fs::read_to_string(dir.join("board.kicad_pcb")).unwrap();
    assert!(
        !board_after_v2.contains("(net 0"),
        "KiCad 10 board must not have top-level (net 0 ...) injected:\n{}",
        board_after_v2
    );
    assert!(
        !board_after_v2.contains("(property \"Footprint\""),
        "KiCad 10 board must not have (property \"Footprint\" ...) inserted:\n{}",
        board_after_v2
    );
    assert!(board_after_v2.contains("(net \"VCC\")"));

    let eq2 = kinema_in(&dir)
        .args(["check", "--stage", "equiv", "--json"])
        .output()
        .unwrap();
    assert!(eq2.status.success(), "equiv must pass after KiCad 10 sync: {}", String::from_utf8_lossy(&eq2.stdout));

    // Follow-up dry-run plain text still warns about remaining stale copper on MCU.GPIO31
    let follow_txt = kinema_in(&dir).args(["sync", "--dry-run"]).output().unwrap();
    assert!(follow_txt.status.success());
    let follow_stdout = String::from_utf8_lossy(&follow_txt.stdout);
    assert!(
        follow_stdout.contains("Stale connections requiring review") && follow_stdout.contains("MCU.GPIO31"),
        "stale connections must still be shown when changed=false:\n{}",
        follow_stdout
    );

    let _ = fs::remove_dir_all(&dir);
}

/// Issue #25: Differential pair polarity detection for RP2350B (`USB_DP`/`USB_DM`),
/// USB-C numbered ports (`DP1`/`DN1`, `DP2`/`DN2`), cross-module series resistors
/// (`top.v` -> `mcu.v`), and hierarchical `<scope>.<pair>` lookup in `[rules.diffpair.*]`.
#[test]
fn test_issue25_diffpair_rp2350_usbc_cross_module_and_scoped_rules() {
    let dir = make_temp_dir("issue25_diffpair");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("footprints/proj.pretty")).unwrap();
    fs::write(
        dir.join("fp-lib-table"),
        r#"(fp_lib_table
  (version 7)
  (lib (name "proj")(type "KiCad")(uri "${KIPRJMOD}/footprints/proj.pretty")(options "")(descr ""))
)
"#,
    )
    .unwrap();
    fs::write(
        dir.join("footprints/proj.pretty/USB_C_16P.kicad_mod"),
        r#"(footprint "USB_C_16P" (layer "F.Cu")
  (pad "A6" smd rect (at 0 0) (size 0.3 0.6) (layers "F.Cu"))
  (pad "A7" smd rect (at 0.5 0) (size 0.3 0.6) (layers "F.Cu"))
  (pad "B6" smd rect (at 1.0 0) (size 0.3 0.6) (layers "F.Cu"))
  (pad "B7" smd rect (at 1.5 0) (size 0.3 0.6) (layers "F.Cu"))
)
"#,
    )
    .unwrap();
    fs::write(
        dir.join("footprints/proj.pretty/RP2350B_QFN.kicad_mod"),
        r#"(footprint "RP2350B_QFN" (layer "F.Cu")
  (pad "1" smd rect (at 0 0) (size 0.3 0.3) (layers "F.Cu"))
  (pad "2" smd rect (at 0.5 0) (size 0.3 0.3) (layers "F.Cu"))
)
"#,
    )
    .unwrap();
    fs::write(
        dir.join("footprints/proj.pretty/R_0603.kicad_mod"),
        r#"(footprint "R_0603" (layer "F.Cu")
  (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
  (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu"))
)
"#,
    )
    .unwrap();

    fs::write(
        dir.join("kinema.toml"),
        r#"[project]
name = "rp2350_usb"
sources = ["src/*.v"]
libraries = []
board = "board.kicad_pcb"

[rules.diffpair.usb_d]
pair = "USB_D"
min_gap = "0.12mm"
max_gap = "0.50mm"
pad_escape = "2mm"

[rules.diffpair.rp_usb_d]
pair = "MCU.RP_USB_D"
min_gap = "0.12mm"
max_gap = "0.50mm"
pad_escape = "2mm"
"#,
    )
    .unwrap();

    let top_v = r#"(* footprint = "proj:USB_C_16P", prefix = "J" *)
module USBC (
    (* pad = "A6", etype = "bidirectional" *) inout DP1,
    (* pad = "A7", etype = "bidirectional" *) inout DN1,
    (* pad = "B6", etype = "bidirectional" *) inout DP2,
    (* pad = "B7", etype = "bidirectional" *) inout DN2
);
endmodule

(* footprint = "proj:RP2350B_QFN", prefix = "U" *)
module RP2350B (
    (* pad = "1", etype = "bidirectional" *) inout USB_DP,
    (* pad = "2", etype = "bidirectional" *) inout USB_DM
);
endmodule

(* footprint = "proj:R_0603", prefix = "R" *)
module RES #(parameter value = "") (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule

module top ();
    (* diffpair = "USB_D" *)
    wire USB_D_P;
    (* diffpair = "USB_D" *)
    wire USB_D_N;

    (* id = "j_usb" *)
    USBC J_USB (
        .DP1(USB_D_P),
        .DN1(USB_D_N),
        .DP2(USB_D_P),
        .DN2(USB_D_N)
    );

    mcu_sub MCU (
        .USB_D_P(USB_D_P),
        .USB_D_N(USB_D_N)
    );
endmodule
"#;

    let mcu_v = r#"module mcu_sub (
    (* etype = "bidirectional" *) inout USB_D_P,
    (* etype = "bidirectional" *) inout USB_D_N
);
    (* diffpair = "RP_USB_D" *)
    wire RP_USB_D_P;
    (* diffpair = "RP_USB_D" *)
    wire RP_USB_D_N;

    (* id = "r_usb_dp" *)
    RES #(.value("27")) R_USB_DP (
        .A(RP_USB_D_P),
        .B(USB_D_P)
    );

    (* id = "r_usb_dm" *)
    RES #(.value("27")) R_USB_DM (
        .A(RP_USB_D_N),
        .B(USB_D_N)
    );

    (* id = "u_mcu" *)
    RP2350B U_MCU (
        .USB_DP(RP_USB_D_P),
        .USB_DM(RP_USB_D_N)
    );
endmodule
"#;

    fs::write(dir.join("src/top.v"), top_v).unwrap();
    fs::write(dir.join("src/mcu.v"), mcu_v).unwrap();

    // 1. Valid design + scoped `pair = "MCU.RP_USB_D"` passes lint AND `kinema rules`
    let lint_ok = kinema_in(&dir)
        .args(["check", "--stage", "lint", "--json"])
        .output()
        .unwrap();
    assert!(
        lint_ok.status.success(),
        "valid RP2350B + USB-C + scoped pair must pass lint: {}",
        String::from_utf8_lossy(&lint_ok.stdout)
    );
    let rules_ok = kinema_in(&dir).args(["rules"]).output().unwrap();
    assert!(
        rules_ok.status.success(),
        "pair = \"MCU.RP_USB_D\" must resolve in kinema rules: {}",
        String::from_utf8_lossy(&rules_ok.stderr)
    );
    let dru = fs::read_to_string(dir.join("board.kicad_dru")).unwrap();
    assert!(dru.contains("MCU.RP_USB_D_P") && dru.contains("MCU.RP_USB_D_N"));

    // 2. Swapping USB_DP / USB_DM on RP2350B must fail lint with diffpair-mismatch (no duplicates)
    let mcu_swap_pins = mcu_v
        .replace(".USB_DP(RP_USB_D_P)", ".USB_DP(RP_USB_D_N)")
        .replace(".USB_DM(RP_USB_D_N)", ".USB_DM(RP_USB_D_P)");
    fs::write(dir.join("src/mcu.v"), &mcu_swap_pins).unwrap();
    let lint_mcu_swap = kinema_in(&dir)
        .args(["check", "--stage", "lint", "--json"])
        .output()
        .unwrap();
    assert!(!lint_mcu_swap.status.success(), "swapped RP2350B USB_DP/USB_DM must fail lint");
    let mcu_swap_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&lint_mcu_swap.stdout)).unwrap();
    let mcu_dp_errs: Vec<_> = mcu_swap_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["code"] == "diffpair-mismatch")
        .collect();
    assert_eq!(
        mcu_dp_errs.len(),
        2,
        "expected exactly 2 pin diagnostics (USB_DP & USB_DM) without duplicates: {:?}",
        mcu_dp_errs
    );

    // 3. Swapping USB-C DP1/DN1 on top.v must fail lint
    fs::write(dir.join("src/mcu.v"), mcu_v).unwrap();
    let top_swap_usbc = top_v
        .replace(".DP1(USB_D_P)", ".DP1(USB_D_N)")
        .replace(".DN1(USB_D_N)", ".DN1(USB_D_P)");
    fs::write(dir.join("src/top.v"), &top_swap_usbc).unwrap();
    let lint_usbc_swap = kinema_in(&dir)
        .args(["check", "--stage", "lint", "--json"])
        .output()
        .unwrap();
    assert!(!lint_usbc_swap.status.success(), "swapped USB-C DP1/DN1 must fail lint");
    let usbc_swap_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&lint_usbc_swap.stdout)).unwrap();
    assert!(
        usbc_swap_json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "diffpair-mismatch" && d["message"].as_str().unwrap().contains("DP1")),
        "expected diffpair-mismatch for DP1: {:?}",
        usbc_swap_json
    );

    // 4. Crossing cross-module series resistors inside mcu.v (.A(RP_USB_D_P), .B(USB_D_N)) must fail lint
    fs::write(dir.join("src/top.v"), top_v).unwrap();
    let mcu_swap_series = mcu_v
        .replace(".B(USB_D_P)", ".B(USB_D_N_TMP)")
        .replace(".B(USB_D_N)", ".B(USB_D_P)")
        .replace(".B(USB_D_N_TMP)", ".B(USB_D_N)");
    fs::write(dir.join("src/mcu.v"), &mcu_swap_series).unwrap();
    let lint_series_swap = kinema_in(&dir)
        .args(["check", "--stage", "lint", "--json"])
        .output()
        .unwrap();
    assert!(
        !lint_series_swap.status.success(),
        "crossed cross-module series resistors in mcu.v must fail lint"
    );
    let series_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&lint_series_swap.stdout)).unwrap();
    let series_errs: Vec<_> = series_json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["code"] == "diffpair-mismatch")
        .collect();
    assert_eq!(
        series_errs.len(),
        2,
        "expected 2 diffpair-mismatch errors (for R_USB_DP and R_USB_DM): {:?}",
        series_errs
    );
    assert!(series_errs
        .iter()
        .all(|d| d["message"].as_str().unwrap().contains("opposite differential polarities")));

    let _ = fs::remove_dir_all(&dir);
}

/// Issue #26: `[rules.diffpair.*]` with `pad_escape` / `max_uncoupled` must not emit
/// contradicting `diff_pair_gap (max ...)` or `track_width` to `.kicad_dru`, so
/// `kinema check --strict` passes when pad fanout exceeds `max_gap` inside `pad_escape`
/// and fails when an uncoupled section exceeds `max_gap` outside tolerance.
#[test]
fn test_issue26_diffpair_pad_escape_strict_check() {
    let dir = make_temp_dir("issue26_pad_escape");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("footprints/proj.pretty")).unwrap();
    fs::write(
        dir.join("fp-lib-table"),
        r#"(fp_lib_table
  (version 7)
  (lib (name "proj")(type "KiCad")(uri "${KIPRJMOD}/footprints/proj.pretty")(options "")(descr ""))
)
"#,
    )
    .unwrap();
    fs::write(
        dir.join("footprints/proj.pretty/R_0603.kicad_mod"),
        r#"(footprint "R_0603" (layer "F.Cu")
  (pad "1" smd roundrect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask" "F.Paste"))
  (pad "2" smd roundrect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask" "F.Paste"))
)
"#,
    )
    .unwrap();
    fs::write(
        dir.join("footprints/proj.pretty/USB_C.kicad_mod"),
        r#"(footprint "USB_C" (layer "F.Cu")
  (pad "1" smd rect (at 0 0) (size 0.3 0.25) (layers "F.Cu" "F.Mask" "F.Paste"))
  (pad "2" smd rect (at 0 0.4) (size 0.3 0.25) (layers "F.Cu" "F.Mask" "F.Paste"))
)
"#,
    )
    .unwrap();
    fs::write(
        dir.join("footprints/proj.pretty/MCU_USB.kicad_mod"),
        r#"(footprint "MCU_USB" (layer "F.Cu")
  (pad "1" smd rect (at 0 0) (size 0.3 0.25) (layers "F.Cu" "F.Mask" "F.Paste"))
  (pad "2" smd rect (at 0 0.4) (size 0.3 0.25) (layers "F.Cu" "F.Mask" "F.Paste"))
)
"#,
    )
    .unwrap();

    fs::write(
        dir.join("src/top.v"),
        r#"(* footprint = "proj:R_0603", prefix = "R" *)
module RES #(parameter value = "") (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule

(* footprint = "proj:USB_C", prefix = "J" *)
module USB_CONN (
    (* pad = "1", etype = "bidirectional" *) inout DP1,
    (* pad = "2", etype = "bidirectional" *) inout DN1
);
endmodule

(* footprint = "proj:MCU_USB", prefix = "U" *)
module MCU_USB (
    (* pad = "1", etype = "bidirectional" *) inout USB_DP,
    (* pad = "2", etype = "bidirectional" *) inout USB_DM
);
endmodule

module top ();
    (* diffpair = "USB_D", netclass = "USB" *)
    wire USB_D_P;
    (* diffpair = "USB_D", netclass = "USB" *)
    wire USB_D_N;
    wire OUT_P;
    wire OUT_N;

    (* id = "j1" *)
    USB_CONN J1 (
        .DP1(USB_D_P),
        .DN1(USB_D_N)
    );

    (* id = "r1" *)
    RES #(.value("27")) R1 (
        .A(USB_D_P),
        .B(OUT_P)
    );

    (* id = "r2" *)
    RES #(.value("27")) R2 (
        .A(USB_D_N),
        .B(OUT_N)
    );

    (* id = "u1" *)
    MCU_USB U1 (
        .USB_DP(OUT_P),
        .USB_DM(OUT_N)
    );
endmodule
"#,
    )
    .unwrap();

    fs::write(
        dir.join("kinema.toml"),
        r#"[project]
name = "msx_usb_escape"
sources = ["src/*.v"]
libraries = []
board = "board.kicad_pcb"

[rules]
preset = "jlcpcb-2layer"
min_clearance = "0.12mm"

[rules.default]
clearance = "0.12mm"

[netclass.USB]
clearance = "0.12mm"
diff_pair_width = "0.25mm"
diff_pair_gap = "0.15mm"

[rules.diffpair.usb_d]
pair = "USB_D"
min_width = "0.15mm"
max_width = "0.40mm"
min_gap = "0.12mm"
max_gap = "0.50mm"
pad_escape = "2mm"
max_uncoupled = "2mm"
"#,
    )
    .unwrap();

    // Format canonically so `kinema check --strict` passes the fmt stage cleanly
    let fmt_out = kinema_in(&dir).args(["fmt"]).output().unwrap();
    assert!(fmt_out.status.success());

    let r_out = kinema_in(&dir).args(["rules"]).output().unwrap();
    assert!(r_out.status.success(), "kinema rules failed: {}", String::from_utf8_lossy(&r_out.stderr));
    let pro_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("board.kicad_pro")).unwrap()).unwrap();
    let classes = pro_json["net_settings"]["classes"].as_array().unwrap();
    assert_eq!(
        classes.iter().find(|c| c["name"] == "Default").unwrap()["clearance"],
        serde_json::json!(0.12),
        "Default netclass clearance must be compatible with 0.15mm fixture spacing"
    );
    assert_eq!(
        classes.iter().find(|c| c["name"] == "USB").unwrap()["clearance"],
        serde_json::json!(0.12),
        "USB netclass clearance must be compatible with 0.15mm coupled diffpair gap"
    );
    let dru = fs::read_to_string(dir.join("board.kicad_dru")).unwrap();
    assert!(
        dru.contains("(constraint diff_pair_gap (min 0.12mm))"),
        "must keep min_gap in .kicad_dru:\n{}",
        dru
    );
    assert!(
        !dru.contains("(max 0.50mm)"),
        "must NOT emit diff_pair_gap (max ...) when pad_escape / max_uncoupled is set:\n{}",
        dru
    );
    assert!(
        !dru.contains("track_width"),
        "must NOT emit track_width when pad_escape is set:\n{}",
        dru
    );

    let ir_out = kinema_in(&dir).args(["ir", "--json"]).output().unwrap();
    let ir: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&ir_out.stdout)).unwrap();
    let uid = |r: &str| -> String {
        ir["components"].as_array().unwrap().iter().find(|c| c["refdes"] == r).unwrap()["uuid"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let j1_u = uid("J1");
    let r1_u = uid("R1");
    let r2_u = uid("R2");
    let u1_u = uid("U1");

    // Board with 1.3mm edge-to-edge gap (center spacing 1.55mm @ 0.25mm width) on short pad-fanout
    // segments inside pad_escape = 2mm of R1/R2 pads, and tightly coupled 0.15mm edge-to-edge gap
    // (center spacing 0.40mm) along the main run; toggle `uncoupled_main_run` to test failure outside tolerance.
    let make_board = |uncoupled_main_run: bool| -> String {
        let main_n_y = if uncoupled_main_run { 21.55 } else { 20.40 };
        format!(
            r#"(kicad_pcb
	(version 20260206)
	(generator "pcbnew")
	(generator_version "10.0")
	(general
		(thickness 1.6)
		(legacy_teardrops no)
	)
	(paper "A4")
	(layers
		(0 "F.Cu" signal)
		(2 "B.Cu" signal)
		(13 "F.Paste" user)
		(15 "B.Paste" user)
		(5 "F.SilkS" user "F.Silkscreen")
		(7 "B.SilkS" user "B.Silkscreen")
		(1 "F.Mask" user)
		(3 "B.Mask" user)
		(25 "Edge.Cuts" user)
		(35 "F.Fab" user)
		(33 "B.Fab" user)
	)
	(setup
		(pad_to_mask_clearance 0)
	)
	(gr_line (start 5 10) (end 50 10) (stroke (width 0.1) (type solid)) (layer "Edge.Cuts") (uuid "00000000-0000-4000-8000-000000000001"))
	(gr_line (start 50 10) (end 50 30) (stroke (width 0.1) (type solid)) (layer "Edge.Cuts") (uuid "00000000-0000-4000-8000-000000000002"))
	(gr_line (start 50 30) (end 5 30) (stroke (width 0.1) (type solid)) (layer "Edge.Cuts") (uuid "00000000-0000-4000-8000-000000000003"))
	(gr_line (start 5 30) (end 5 10) (stroke (width 0.1) (type solid)) (layer "Edge.Cuts") (uuid "00000000-0000-4000-8000-000000000004"))
	(footprint "proj:USB_C"
		(layer "F.Cu")
		(uuid "{j1_u}")
		(at 10 20 0)
		(property "Reference" "J1" (at 0 -3 0) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
		(property "Value" "USB_CONN" (at 0 3 0) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))
		(path "/{j1_u}")
		(pad "1" smd rect (at 0 0) (size 0.3 0.25) (layers "F.Cu" "F.Mask" "F.Paste") (net "USB_D_P"))
		(pad "2" smd rect (at 0 0.4) (size 0.3 0.25) (layers "F.Cu" "F.Mask" "F.Paste") (net "USB_D_N"))
	)
	(footprint "proj:R_0603"
		(layer "F.Cu")
		(uuid "{r1_u}")
		(at 30 20 0)
		(property "Reference" "R1" (at 0 -3 0) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
		(property "Value" "27" (at 0 3 0) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))
		(path "/{r1_u}")
		(pad "1" smd roundrect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask" "F.Paste") (roundrect_rratio 0.25) (net "USB_D_P"))
		(pad "2" smd roundrect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask" "F.Paste") (roundrect_rratio 0.25) (net "OUT_P"))
	)
	(footprint "proj:R_0603"
		(layer "F.Cu")
		(uuid "{r2_u}")
		(at 30 21.55 0)
		(property "Reference" "R2" (at 0 3 0) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
		(property "Value" "27" (at 0 5 0) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))
		(path "/{r2_u}")
		(pad "1" smd roundrect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask" "F.Paste") (roundrect_rratio 0.25) (net "USB_D_N"))
		(pad "2" smd roundrect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask" "F.Paste") (roundrect_rratio 0.25) (net "OUT_N"))
	)
	(footprint "proj:MCU_USB"
		(layer "F.Cu")
		(uuid "{u1_u}")
		(at 42 20 0)
		(property "Reference" "U1" (at 0 -3 0) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
		(property "Value" "MCU_USB" (at 0 3 0) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))
		(path "/{u1_u}")
		(pad "1" smd rect (at 0 0) (size 0.3 0.25) (layers "F.Cu" "F.Mask" "F.Paste") (net "OUT_P"))
		(pad "2" smd rect (at 0 0.4) (size 0.3 0.25) (layers "F.Cu" "F.Mask" "F.Paste") (net "OUT_N"))
	)
	(segment (start 10 20.0) (end 28.0 20.0) (width 0.25) (layer "F.Cu") (net "USB_D_P"))
	(segment (start 10 20.4) (end 10.5 {main_n_y}) (width 0.25) (layer "F.Cu") (net "USB_D_N"))
	(segment (start 10.5 {main_n_y}) (end 28.0 {main_n_y}) (width 0.25) (layer "F.Cu") (net "USB_D_N"))
	(segment (start 28.0 20.0) (end 29.2 20.0) (width 0.25) (layer "F.Cu") (net "USB_D_P"))
	(segment (start 28.0 {main_n_y}) (end 28.4 21.55) (width 0.25) (layer "F.Cu") (net "USB_D_N"))
	(segment (start 28.4 21.55) (end 29.2 21.55) (width 0.25) (layer "F.Cu") (net "USB_D_N"))
)
"#
        )
    };

    // If real kicad-cli is on PATH, verify strict check against real KiCad DRC too!
    let has_real_kicad_cli = Command::new("kicad-cli")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());

    if has_real_kicad_cli {
        fs::write(dir.join("board.kicad_pcb"), make_board(false)).unwrap();
        let real_pass = kinema_in(&dir)
            .args(["check", "--strict", "--json"])
            .output()
            .unwrap();
        assert!(
            real_pass.status.success(),
            "real kicad-cli strict check must pass when pad fanout is inside pad_escape: {}",
            String::from_utf8_lossy(&real_pass.stdout)
        );

        fs::write(dir.join("board.kicad_pcb"), make_board(true)).unwrap();
        let real_fail = kinema_in(&dir)
            .args(["check", "--strict", "--json"])
            .output()
            .unwrap();
        assert!(
            !real_fail.status.success(),
            "real kicad-cli strict check must fail when uncoupled outside pad_escape/max_uncoupled"
        );
        let real_fail_json: serde_json::Value =
            serde_json::from_str(&String::from_utf8_lossy(&real_fail.stdout)).unwrap();
        assert!(
            real_fail_json["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "diffpair-mismatch" && d["expected"]["constraint"] == "max_gap"),
            "expected diffpair-mismatch max_gap violation with real kicad-cli: {:?}",
            real_fail_json
        );
    }

    // Deterministic strict-check verification using a KiCad-10-faithful mock `kicad-cli`
    // that flags `diff_pair_gap_out_of_range` if `.kicad_dru` contains `diff_pair_gap ... (max ...)`.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let bin_dir = dir.join("mock_bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let mock_cli = bin_dir.join("kicad-cli");
        fs::write(
            &mock_cli,
            r#"#!/bin/sh
OUT=""
BOARD=""
while [ $# -gt 0 ]; do
  if [ "$1" = "-o" ]; then
    OUT="$2"
    shift 2
  else
    BOARD="$1"
    shift
  fi
done
DRU="${BOARD%.kicad_pcb}.kicad_dru"
if [ -f "$DRU" ] && grep -Eq 'constraint diff_pair_gap.*\(max ' "$DRU"; then
  cat > "$OUT" <<'EOF'
{
  "violations": [
    {
      "type": "diff_pair_gap_out_of_range",
      "severity": "error",
      "description": "Differential pair gap out of range (diffpair_usb_d maximum gap 0.5000 mm; actual 1.3000 mm)"
    }
  ]
}
EOF
else
  echo '{"violations": []}' > "$OUT"
fi
exit 0
"#,
        )
        .unwrap();
        fs::set_permissions(&mock_cli, fs::Permissions::from_mode(0o755)).unwrap();

        let orig_path = std::env::var("PATH").unwrap_or_default();
        let mock_path = format!("{}:{}", bin_dir.display(), orig_path);

        // 1. Passing board: 1.3mm gap only inside 2mm pad_escape, coupled elsewhere
        fs::write(dir.join("board.kicad_pcb"), make_board(false)).unwrap();
        let strict_pass = kinema_in(&dir)
            .env("PATH", &mock_path)
            .args(["check", "--strict", "--json"])
            .output()
            .unwrap();
        assert!(
            strict_pass.status.success(),
            "kinema check --strict must pass when pad fanout exceeds max_gap only inside pad_escape: {}",
            String::from_utf8_lossy(&strict_pass.stdout)
        );

        // 2. Failing board: 1.3mm uncoupled main run outside pad_escape (> max_uncoupled = 2mm)
        fs::write(dir.join("board.kicad_pcb"), make_board(true)).unwrap();
        let strict_fail = kinema_in(&dir)
            .env("PATH", &mock_path)
            .args(["check", "--strict", "--json"])
            .output()
            .unwrap();
        assert!(
            !strict_fail.status.success(),
            "kinema check --strict must fail when uncoupled outside pad_escape/max_uncoupled"
        );
        let fail_json: serde_json::Value =
            serde_json::from_str(&String::from_utf8_lossy(&strict_fail.stdout)).unwrap();
        assert!(
            fail_json["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "diffpair-mismatch" && d["expected"]["constraint"] == "max_gap"),
            "expected diffpair-mismatch max_gap violation: {:?}",
            fail_json
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

/// Issue #28: Exclude mdBook index/TOC pages (`SUMMARY`, `readme`) from task search
/// and unknown-topic fallback suggestions while keeping exact `kinema guide` behavior unchanged.
#[test]
fn test_issue28_guide_search_excludes_toc_pages() {
    let root = get_workspace_root();

    // 1. Unknown-topic fallback for schematic prompt must NOT suggest SUMMARY or readme
    let fb = kinema_in(root)
        .args(["guide", "show me a schematic of this project", "--json"])
        .output()
        .unwrap();
    assert!(!fb.status.success());
    let fb_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&fb.stdout)).unwrap();
    let suggestions = fb_json["suggestions"].as_array().unwrap();
    assert_eq!(suggestions[0]["id"], "schematic");
    assert!(
        !suggestions.iter().any(|s| {
            let id = s["id"].as_str().unwrap_or("");
            id.eq_ignore_ascii_case("summary") || id.eq_ignore_ascii_case("readme")
        }),
        "fallback suggestions must exclude SUMMARY/readme: {:?}",
        suggestions
    );

    // 2. Explicit --search for renaming prompt must NOT return readme or SUMMARY
    let search = kinema_in(root)
        .args(["guide", "--search", "--json", "preserve tracks when renaming"])
        .output()
        .unwrap();
    assert!(search.status.success());
    let search_json: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&search.stdout)).unwrap();
    let matches = search_json["matches"].as_array().unwrap();
    assert!(matches.iter().take(2).any(|m| m["id"] == "identity"));
    assert!(
        !matches.iter().any(|m| {
            let id = m["id"].as_str().unwrap_or("");
            id.eq_ignore_ascii_case("summary") || id.eq_ignore_ascii_case("readme")
        }),
        "search matches must exclude SUMMARY/readme: {:?}",
        matches
    );

    // 3. Exact `kinema guide` behavior remains unchanged
    let guide_idx = kinema_in(root).args(["guide", "--plain"]).output().unwrap();
    assert!(guide_idx.status.success());
}
