pub mod footprint;
pub mod netlist;
pub mod pcb_parser;
pub mod rules_gen;
pub mod sexpr;
pub mod sync;

pub use footprint::{
    parse_kicad_mod, FootprintInfo, FootprintResolveError, FootprintResolver, FootprintResolverOptions,
    FpLibTable,
};
pub use netlist::generate_kicad_netlist;
pub use pcb_parser::{
    parse_kicad_pcb, parse_kicad_pcb_with_geometry, transform_kicad_point, PcbArc, PcbBoard,
    PcbFootprint, PcbPad, PcbParser, PcbSegment, PcbVia,
};
pub use rules_gen::{
    generate_kicad_dru, generate_kicad_dru_with_rules, generate_kicad_pro, merge_kicad_pro,
    merge_kicad_pro_with_config, merge_kicad_pro_with_rules, parse_strict_length_mm,
    resolve_physical_rules, ResolvedDiffPairRule, ResolvedLengthRule, ResolvedPhysicalRules,
    ResolvedSkewRule, RuleValidationError,
};
pub use sync::{
    format_sync_plan_text, sync_board, StaleConnection, SyncComponentChange, SyncErrorItem,
    SyncOutput, SyncPlan,
};

#[cfg(test)]
mod tests {
    use super::*;
    use kinema_elab::ir::*;
    use std::time::Instant;

    #[test]
    fn test_generate_kicad_netlist() {
        let ir = FlatNetlistIR {
            top_module: "timer_core".into(),
            components: vec![
                FlatComponent {
                    path: "U1".into(),
                    module_name: "NE555".into(),
                    identity_key: "a3f9".into(),
                    uuid: "12345678-1234-5678-1234-567812345678".into(),
                    refdes: "U1".into(),
                    prefix: "U".into(),
                    footprint: "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm".into(),
                    mpn: Some("NE555DR".into()),
                    value: None,
                    dnp: false,
                    properties: {
                        let mut m = std::collections::BTreeMap::new();
                        m.insert("LCSC PN".into(), "C546649".into());
                        m
                    },
                    pads: vec![
                        ComponentPad {
                            component_path: "U1".into(),
                            component_ref: "U1".into(),
                            pad_number: "8".into(),
                            port_name: "VCC".into(),
                            etype: "power_in".into(),
                            decouple_required: false,
                        },
                    ],
                },
            ],
            nets: vec![
                FlatNet {
                    name: "VCC".into(),
                    pads: vec![
                        ComponentPad {
                            component_path: "U1".into(),
                            component_ref: "U1".into(),
                            pad_number: "8".into(),
                            port_name: "VCC".into(),
                            etype: "power_in".into(),
                            decouple_required: false,
                        },
                    ],
                    width: Some("0.5mm".into()),
                    current: Some("1.0A".into()),
                    netclass: Some("Power".into()),
                    diffpair: None,
                },
            ],
            nearby_groups: vec![],
            join_nodes: vec![],
            diffpairs: vec![],
        };

        let net_output = generate_kicad_netlist(&ir);
        assert!(net_output.contains("(export (version \"E\")"));
        assert!(net_output.contains("(comp (ref \"U1\")"));
        assert!(net_output.contains("(property (name \"LCSC PN\") (value \"C546649\"))"));
        assert!(net_output.contains("(net (code \"1\") (name \"VCC\")"));
    }

    #[test]
    fn test_fast_selective_parser_large_pcb_benchmark() {
        // Synthesize ~10MB dummy PCB with footprints, nets, and 100,000+ skipped segments/zones
        let mut pcb = String::with_capacity(12 * 1024 * 1024);
        pcb.push_str("(kicad_pcb (version 20240108) (generator \"kinema_bench\")\n");
        pcb.push_str("  (net 0 \"\")\n");
        pcb.push_str("  (net 1 \"GND\")\n");
        pcb.push_str("  (net 2 \"VCC\")\n");

        // Footprint 1
        pcb.push_str("  (footprint \"Package_SO:SOIC-8_3.9x4.9mm_P1.27mm\" (layer \"F.Cu\")\n");
        pcb.push_str("    (tstamp \"a3f9-uuid-0001\")\n");
        pcb.push_str("    (property \"Reference\" \"U1\" (at 0 0 0))\n");
        pcb.push_str("    (property \"Value\" \"NE555DR\" (at 0 1 0))\n");
        pcb.push_str("    (pad \"1\" smd rect (at -1 -1) (size 0.5 1) (net 1 \"GND\") (pinfunction \"GND\") (pintype \"power_in\"))\n");
        pcb.push_str("    (pad \"8\" smd rect (at 1 1) (size 0.5 1) (net 2 \"VCC\") (pinfunction \"VCC\") (pintype \"power_in\"))\n");
        pcb.push_str("  )\n");

        // Massive number of skipped zone polygons and trace segments
        for i in 0..120_000 {
            pcb.push_str(&format!(
                "  (segment (start {} {}) (end {} {}) (width 0.2) (layer \"F.Cu\") (net 1))\n",
                i, i + 1, i + 2, i + 3
            ));
        }

        // Footprint 2 at end of file
        pcb.push_str("  (footprint \"Capacitor_SMD:C_0603_1608Metric\" (layer \"F.Cu\")\n");
        pcb.push_str("    (tstamp \"c1-uuid-0002\")\n");
        pcb.push_str("    (property \"Reference\" \"C1\" (at 5 5 0))\n");
        pcb.push_str("    (property \"Value\" \"100n\" (at 5 6 0))\n");
        pcb.push_str("    (pad \"1\" smd rect (at 5 5) (size 0.5 0.5) (net 2 \"VCC\"))\n");
        pcb.push_str("    (pad \"2\" smd rect (at 6 5) (size 0.5 0.5) (net 1 \"GND\"))\n");
        pcb.push_str("  )\n");

        pcb.push_str(")\n");

        let size_mb = pcb.len() as f64 / (1024.0 * 1024.0);
        assert!(size_mb >= 9.0, "Fixture must be ~10MB+ (actual: {:.2} MB)", size_mb);

        let start = Instant::now();
        let board = parse_kicad_pcb(&pcb).expect("Selective parsing must succeed");
        let duration = start.elapsed();

        println!("Selective parsing of {:.2} MB took {:?}", size_mb, duration);

        // Verification: Correct extraction of footprints and nets despite skipping 120,000 segments
        assert_eq!(board.footprints.len(), 2);
        assert_eq!(board.footprints[0].refdes, "U1");
        assert_eq!(board.footprints[0].pads.len(), 2);
        assert_eq!(board.footprints[1].refdes, "C1");
        assert_eq!(board.nets.len(), 3);

        // DoD requirement: fast parsing of tens of MBs of S-expressions
        assert!(
            duration.as_millis() < 800,
            "Parsing {:.2}MB took too long: {:?}",
            size_mb,
            duration
        );
    }

    #[test]
    fn test_kicad10_pcb_parsing_and_utf8() {
        let pcb = r#"(kicad_pcb (version 20241001) (generator "kicad_10")
  (footprint "Resistor_SMD:R_0603_1608Metric" (layer "F.Cu")
    (tstamp "r1-uuid-0001")
    (property "Reference" "R1" (at 0 0 0))
    (property "Value" "10kΩ" (at 0 1 0))
    (property "mpn" "RT0603BRE0710KL")
    (pad "1" smd rect (at -1 0) (size 0.5 0.5) (net "電源_3.3V") (pinfunction "1") (pintype "passive"))
    (pad "2" smd rect (at 1 0) (size 0.5 0.5) (net "GND") (pinfunction "2") (pintype "passive"))
  )
)
"#;
        let board = parse_kicad_pcb(pcb).expect("Parse KiCad 10 board");
        assert_eq!(board.footprints.len(), 1);
        let fp = &board.footprints[0];
        assert_eq!(fp.refdes, "R1");
        assert_eq!(fp.value, "10kΩ", "UTF-8 string with Greek Omega must not be corrupted");
        assert_eq!(fp.pads.len(), 2);
        assert_eq!(fp.pads[0].pad_number, "1");
        assert_eq!(fp.pads[0].net_name, "電源_3.3V", "KiCad 10 (net \"NAME\") and UTF-8 must be parsed");
        assert_eq!(fp.pads[1].pad_number, "2");
        assert_eq!(fp.pads[1].net_name, "GND");
    }

    #[test]
    fn test_parse_kicad_mod_sot23_5() {
        let content = r#"
(footprint "Package_TO_SOT_SMD:SOT-23-5"
  (version 20240108)
  (pad "1" smd rect (at -0.95 -1.35) (size 0.6 1.05))
  (pad "2" smd rect (at 0 -1.35) (size 0.6 1.05))
  (pad "3" smd rect (at 0.95 -1.35) (size 0.6 1.05))
  (pad "4" smd rect (at 0.95 1.35) (size 0.6 1.05))
  (pad "5" smd rect (at -0.95 1.35) (size 0.6 1.05))
)
"#;
        let info = parse_kicad_mod(content).expect("parse SOT-23-5");
        assert_eq!(info.pad_count, 5, "SOT-23-5 must have exactly 5 pads, never guessed as 3");
        assert_eq!(info.pads, vec!["1", "2", "3", "4", "5"]);
    }

    #[test]
    fn test_fp_lib_table_parsing() {
        let table_str = r#"
(fp_lib_table
  (version 7)
  (lib (name "Package_TO_SOT_SMD")(type "KiCad")(uri "footprints/Package_TO_SOT_SMD.pretty")(options "")(descr ""))
  (lib (name "Resistor_SMD")(type "KiCad")(uri "footprints/Resistor_SMD.pretty")(options "")(descr ""))
)
"#;
        let table = FpLibTable::parse(table_str, Some(std::path::Path::new("/project"))).expect("parse fp-lib-table");
        assert_eq!(table.libraries.len(), 2);
        assert!(table.libraries.contains_key("Package_TO_SOT_SMD"));
        assert!(table.libraries.contains_key("Resistor_SMD"));
    }

    #[test]
    fn test_fp_lib_table_parsing_with_kiprjmod() {
        let table_str = r#"
(fp_lib_table
  (version 7)
  (lib (name "Custom_Lib")(type "KiCad")(uri "${KIPRJMOD}/footprints/Custom.pretty")(options "")(descr ""))
)
"#;
        let base = std::path::Path::new("/workspace/my_board");
        let table = FpLibTable::parse(table_str, Some(base)).expect("parse fp-lib-table with KIPRJMOD");
        assert_eq!(
            table.libraries.get("Custom_Lib"),
            Some(&base.join("footprints/Custom.pretty"))
        );
    }

    #[test]
    fn test_fp_lib_table_merging() {
        let global_str = r#"
(fp_lib_table
  (version 7)
  (lib (name "Resistor_SMD")(type "KiCad")(uri "/global/footprints/Resistor_SMD.pretty")(options "")(descr ""))
  (lib (name "Capacitor_SMD")(type "KiCad")(uri "/global/footprints/Capacitor_SMD.pretty")(options "")(descr ""))
)
"#;
        let project_str = r#"
(fp_lib_table
  (version 7)
  (lib (name "Resistor_SMD")(type "KiCad")(uri "${KIPRJMOD}/custom_resistors.pretty")(options "")(descr ""))
  (lib (name "My_Sensors")(type "KiCad")(uri "${KIPRJMOD}/sensors.pretty")(options "")(descr ""))
)
"#;
        let mut global_table = FpLibTable::parse(global_str, None).expect("parse global table");
        let project_dir = std::path::Path::new("/project");
        let project_table = FpLibTable::parse(project_str, Some(project_dir)).expect("parse project table");

        // Merge: project entries override/supplement global entries
        global_table.libraries.extend(project_table.libraries);

        assert_eq!(global_table.libraries.len(), 3);
        // Overridden by project
        assert_eq!(
            global_table.libraries.get("Resistor_SMD"),
            Some(&project_dir.join("custom_resistors.pretty"))
        );
        // Kept from global
        assert_eq!(
            global_table.libraries.get("Capacitor_SMD"),
            Some(&std::path::PathBuf::from("/global/footprints/Capacitor_SMD.pretty"))
        );
        // Added from project
        assert_eq!(
            global_table.libraries.get("My_Sensors"),
            Some(&project_dir.join("sensors.pretty"))
        );
    }

    #[test]
    fn test_fp_lib_table_nested_table_parsing() {
        let temp_dir = std::env::temp_dir().join(format!("kinema_test_nested_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);

        let child_table_path = temp_dir.join("template_fp_lib_table");
        let child_content = r#"
(fp_lib_table
  (version 7)
  (lib (name "Connector_JST")(type "KiCad")(uri "${KICAD_FOOTPRINT_DIR}/Connector_JST.pretty")(options "")(descr ""))
  (lib (name "Package_QFP")(type "KiCad")(uri "${KICAD_FOOTPRINT_DIR}/Package_QFP.pretty")(options "")(descr ""))
)
"#;
        std::fs::write(&child_table_path, child_content).expect("write child table");

        let parent_content = format!(
            r#"
(fp_lib_table
  (version 7)
  (lib (name "KiCad")(type "Table")(uri "{}")(options "")(descr ""))
  (lib (name "Local_Lib")(type "KiCad")(uri "/local/footprints.pretty")(options "")(descr ""))
)
"#,
            child_table_path.to_string_lossy()
        );

        let mut env_vars = std::collections::HashMap::new();
        env_vars.insert("KICAD_FOOTPRINT_DIR".to_string(), "/kicad/footprints".to_string());

        let table = FpLibTable::parse_with_env(&parent_content, Some(&temp_dir), &env_vars)
            .expect("parse nested fp-lib-table");

        assert_eq!(table.libraries.len(), 3);
        assert!(!table.libraries.contains_key("KiCad"), "Nested table container itself should not be in libraries");
        assert_eq!(
            table.libraries.get("Connector_JST"),
            Some(&std::path::PathBuf::from("/kicad/footprints/Connector_JST.pretty"))
        );
        assert_eq!(
            table.libraries.get("Package_QFP"),
            Some(&std::path::PathBuf::from("/kicad/footprints/Package_QFP.pretty"))
        );
        assert_eq!(
            table.libraries.get("Local_Lib"),
            Some(&std::path::PathBuf::from("/local/footprints.pretty"))
        );

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_merge_kicad_pro_preserves_settings_and_emits_patterns() {
        let ir = FlatNetlistIR {
            top_module: "timer_core".into(),
            components: vec![],
            nets: vec![
                FlatNet {
                    name: "VCC".into(),
                    pads: vec![],
                    width: Some("0.5mm".into()),
                    current: None,
                    netclass: Some("Power".into()),
                    diffpair: None,
                },
                FlatNet {
                    name: "GND".into(),
                    pads: vec![],
                    width: Some("0.5mm".into()),
                    current: None,
                    netclass: Some("Power".into()),
                    diffpair: None,
                },
            ],
            nearby_groups: vec![],
            join_nodes: vec![],
            diffpairs: vec![],
        };

        let existing_pro = r#"{
  "board": {
    "design_settings": {
      "rules": {
        "max_error": 0.005
      }
    }
  },
  "sheets": [
    ["uuid-root", ""]
  ]
}"#;

        let merged_json = merge_kicad_pro(&ir, Some(existing_pro)).expect("merge pro");
        let parsed: serde_json::Value = serde_json::from_str(&merged_json).expect("valid json");

        // Existing settings preserved
        assert!(parsed.get("board").is_some(), "Existing board settings must be preserved");
        assert!(parsed.get("sheets").is_some(), "Existing sheets settings must be preserved");

        // Netclass generated
        let classes = parsed["net_settings"]["classes"].as_array().expect("classes array");
        assert!(classes.iter().any(|c| c["name"] == "Power" && c["track_width"] == 0.5));

        // Netclass patterns generated
        let patterns = parsed["net_settings"]["netclass_patterns"].as_array().expect("netclass_patterns array");
        assert!(patterns.iter().any(|p| p["netclass"] == "Power" && p["pattern"] == "VCC"));
        assert!(patterns.iter().any(|p| p["netclass"] == "Power" && p["pattern"] == "GND"));
    }

    #[test]
    fn test_merge_kicad_pro_with_mil_unit() {
        let ir = FlatNetlistIR {
            top_module: "test_mil".into(),
            components: vec![],
            nets: vec![
                FlatNet {
                    name: "RF_SIG".into(),
                    pads: vec![],
                    width: Some("10mil".into()),
                    current: None,
                    netclass: Some("HighSpeed".into()),
                    diffpair: None,
                },
            ],
            nearby_groups: vec![],
            join_nodes: vec![],
            diffpairs: vec![],
        };

        let merged_json = merge_kicad_pro(&ir, None).expect("merge pro");
        let parsed: serde_json::Value = serde_json::from_str(&merged_json).expect("valid json");

        let classes = parsed["net_settings"]["classes"].as_array().expect("classes array");
        let hs_class = classes.iter().find(|c| c["name"] == "HighSpeed").expect("HighSpeed class exists");
        assert_eq!(hs_class["track_width"], 0.254, "10mil must be converted to 0.254mm");
    }

    #[test]
    fn test_kicad_multiver_fixture_discovery_and_resolution() {
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let fixture_dir = manifest_dir.join("fixtures/kicad_multiver");
        let config_dir = fixture_dir.join("config");
        let footprints_dir = fixture_dir.join("footprints");

        // 1. Default discovery (using kicad_config_home in options pointing to config):
        // Must prioritize 10.0/ over root fp-lib-table, follow nested table, and resolve Package_SO via KICAD10_FOOTPRINT_DIR
        let options = FootprintResolverOptions {
            fp_lib_table: None,
            kicad_config_dir: None,
            kicad_config_home: Some(config_dir.clone()),
            kicad_footprint_dir: Some(footprints_dir.clone()),
            search_dirs: vec![],
        };

        let resolver = FootprintResolver::auto_discover_with_options(manifest_dir, &options);

        let table = resolver.table.as_ref().expect("Table must be discovered");
        assert!(table.libraries.contains_key("Package_SO"), "Package_SO must be in 10.0 table: {:?}", table.libraries);
        assert!(!table.libraries.contains_key("Legacy_SO"), "Legacy_SO must not be in 10.0 table");
        assert_eq!(
            table.libraries.get("Package_SO"),
            Some(&footprints_dir.join("Package_SO.pretty"))
        );

        let fp = resolver.resolve("Package_SO:SOIC-8_3.9x4.9mm_P1.27mm");
        assert!(fp.is_ok(), "Package_SO must be resolved via 10.0 nested table in default discovery: {:?}", fp.err());
        assert_eq!(fp.unwrap().pad_count, 8);

        // 2. Explicit config dir pointing directly to config/:
        // When explicit_config_dir is Some, it must use the root table directly and resolve Legacy_SO via KISYSMOD
        let explicit_options = FootprintResolverOptions {
            fp_lib_table: None,
            kicad_config_dir: Some(config_dir),
            kicad_config_home: None,
            kicad_footprint_dir: Some(footprints_dir.clone()),
            search_dirs: vec![],
        };
        let explicit_resolver = FootprintResolver::auto_discover_with_options(manifest_dir, &explicit_options);
        let exp_table = explicit_resolver.table.as_ref().expect("Explicit table must be discovered");
        assert!(exp_table.libraries.contains_key("Legacy_SO"), "Legacy_SO must be in root table: {:?}", exp_table.libraries);
        assert!(!exp_table.libraries.contains_key("Package_SO"), "Package_SO must not be in root table");
        assert_eq!(
            exp_table.libraries.get("Legacy_SO"),
            Some(&footprints_dir.join("Legacy_SO.pretty"))
        );

        let legacy_fp = explicit_resolver.resolve("Legacy_SO:SOIC-8_Legacy");
        assert!(legacy_fp.is_ok(), "Legacy_SO must be resolved via root table when config dir is explicitly specified: {:?}", legacy_fp.err());
    }

    #[test]
    fn test_fp_lib_table_parsing_with_empty_base_dir_kiprjmod() {
        let table_str = r#"
(fp_lib_table
  (version 7)
  (lib (name "mylib")(type "KiCad")(uri "${KIPRJMOD}/footprints/mylib.pretty")(options "")(descr ""))
)
"#;
        // Path::new("fp-lib-table").parent() is Some(Path::new(""))
        let empty_parent = std::path::Path::new("fp-lib-table").parent();
        assert_eq!(empty_parent, Some(std::path::Path::new("")));

        let table = FpLibTable::parse(table_str, empty_parent)
            .expect("parse fp-lib-table with empty parent");
        assert_eq!(
            table.libraries.get("mylib"),
            Some(&std::path::PathBuf::from("./footprints/mylib.pretty"))
        );
    }

    #[test]
    fn test_parse_kicad_mod_ignores_strings_and_pad_prefix_keywords() {
        let mod_content = r#"(footprint "QFN-4-1EP"
  (descr "QFN-4 (pads 0.78x0.22) with \"(pad 99)\" escaped text")
  (tags "QFN (pad_test)")
  (pad_to_paste_clearance -0.05)
  (pad_to_mask_clearance 0.1)
  (pad "1" smd roundrect (at -1 -1) (size 0.5 0.5) (layers "F.Cu"))
  (pad "2" smd roundrect (at -1 1) (size 0.5 0.5) (layers "F.Cu"))
  (pad "3" smd roundrect (at 1 1) (size 0.5 0.5) (layers "F.Cu"))
  (pad "4" smd roundrect (at 1 -1) (size 0.5 0.5) (layers "F.Cu"))
  (pad "5" smd rect (at 0 0) (size 1 1) (layers "F.Cu"))
  (pad "5" smd rect (at 0 0) (size 0.8 0.8) (layers "F.Paste"))
  (pad "" np_thru_hole circle (at 0 2) (size 0.5 0.5) (layers "*.Cu"))
)
"#;
        let info = parse_kicad_mod(mod_content).expect("parse_kicad_mod must succeed");
        assert_eq!(info.name, "QFN-4-1EP");
        assert_eq!(info.pad_count, 5);
        assert_eq!(info.pads, vec!["1", "2", "3", "4", "5"]);
    }

    #[test]
    fn test_merge_kicad_pro_with_rules_preset_and_overrides() {
        let ir = FlatNetlistIR {
            top_module: "demo".into(),
            components: vec![],
            nets: vec![],
            nearby_groups: vec![],
            join_nodes: vec![],
            diffpairs: vec![],
        };

        let existing_pro = r#"{
  "board": {
    "design_settings": {
      "rules": {
        "max_error": 0.005
      }
    }
  },
  "net_settings": {
    "classes": [
      {
        "name": "Default",
        "clearance": 0.2,
        "track_width": 0.25,
        "bus_width": 12
      }
    ]
  },
  "pcbnew": { "custom_key": true }
}"#;

        let rules = kinema_syntax::project::RulesSection {
            preset: Some("jlcpcb-2layer".into()),
            default: Some(kinema_syntax::project::DefaultNetclassConfig {
                track_width: Some("0.18mm".into()),
                ..Default::default()
            }),
            min_clearance: None,
            min_track_width: None,
            min_via_diameter: None,
            min_via_drill: None,
            min_hole_to_hole: None,
            min_copper_edge_clearance: Some("0.35mm".into()),
            ..Default::default()
        };

        let merged = merge_kicad_pro_with_rules(&ir, Some(existing_pro), Some(&rules))
            .expect("merge with rules");
        let parsed: serde_json::Value = serde_json::from_str(&merged).expect("valid json");

        // Preserves existing KiCad settings
        assert_eq!(parsed["pcbnew"]["custom_key"], true);
        assert_eq!(parsed["board"]["design_settings"]["rules"]["max_error"], 0.005);

        // Applies preset + overrides to board.design_settings.rules
        let br = &parsed["board"]["design_settings"]["rules"];
        assert_eq!(br["min_clearance"], 0.127);
        assert_eq!(br["min_track_width"], 0.127);
        assert_eq!(br["min_via_diameter"], 0.45);
        assert_eq!(br["min_through_hole_diameter"], 0.2);
        assert_eq!(br["min_hole_to_hole"], 0.25);
        assert_eq!(br["min_copper_edge_clearance"], 0.35);

        // Applies preset + override to Default netclass while preserving bus_width
        let def = parsed["net_settings"]["classes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == "Default")
            .unwrap();
        assert_eq!(def["clearance"], 0.127);
        assert_eq!(def["track_width"], 0.18);
        assert_eq!(def["via_diameter"], 0.6);
        assert_eq!(def["via_drill"], 0.3);
        assert_eq!(def["bus_width"], 12);
    }

    #[test]
    fn test_sexpr_roundtrip_escapes_utf8_and_errors() {
        let src = r#"(kicad_pcb (version 20241229) (generator "kinema \"test\"")
  (net 1 "電源_3.3V")
  (property "Note" "line1\nline2\\end")
)"#;
        let parsed = sexpr::parse_sexpr(src).expect("parse valid sexpr");
        let formatted = sexpr::format_sexpr(&parsed);
        let reparsed = sexpr::parse_sexpr(&formatted).expect("reparse formatted sexpr");
        assert_eq!(parsed, reparsed, "sexpr round-trip must preserve AST identically");

        assert!(sexpr::parse_sexpr("(kicad_pcb (unclosed)").is_err());
        assert!(sexpr::parse_sexpr("(kicad_pcb \"unterminated)").is_err());
        assert!(sexpr::parse_sexpr("(kicad_pcb) trailing").is_err());
        assert!(sexpr::parse_sexpr(")").is_err());
    }

    #[test]
    fn test_pcb_arc_length_and_kicad_rotation_transform() {
        // Quarter circle of radius 10 centered at (0, 0): length = 5 * pi
        let quarter = PcbArc {
            start_x: 10.0,
            start_y: 0.0,
            mid_x: 10.0 * std::f64::consts::FRAC_1_SQRT_2,
            mid_y: 10.0 * std::f64::consts::FRAC_1_SQRT_2,
            end_x: 0.0,
            end_y: 10.0,
            width: 0.2,
            layer: "F.Cu".into(),
            net_code: 1,
            net_name: "N1".into(),
        };
        let expected_q = 5.0 * std::f64::consts::PI;
        assert!(
            (quarter.length() - expected_q).abs() < 1e-4,
            "quarter arc length expected {}, got {}",
            expected_q,
            quarter.length()
        );

        // Collinear arc falls back cleanly to straight sum
        let straight = PcbArc {
            start_x: 0.0,
            start_y: 0.0,
            mid_x: 3.0,
            mid_y: 0.0,
            end_x: 10.0,
            end_y: 0.0,
            width: 0.2,
            layer: "F.Cu".into(),
            net_code: 1,
            net_name: "N1".into(),
        };
        assert!((straight.length() - 10.0).abs() < 1e-6);

        // KiCad rotation: local (2, 0) around (10, 20)
        let (x0, y0) = transform_kicad_point(10.0, 20.0, 0.0, 2.0, 0.0);
        assert!((x0 - 12.0).abs() < 1e-6 && (y0 - 20.0).abs() < 1e-6);
        let (x90, y90) = transform_kicad_point(10.0, 20.0, 90.0, 2.0, 0.0);
        assert!((x90 - 10.0).abs() < 1e-6 && (y90 - 18.0).abs() < 1e-6);
        let (x180, y180) = transform_kicad_point(10.0, 20.0, 180.0, 2.0, 0.0);
        assert!((x180 - 8.0).abs() < 1e-6 && (y180 - 20.0).abs() < 1e-6);
        let (x270, y270) = transform_kicad_point(10.0, 20.0, 270.0, 2.0, 0.0);
        assert!((x270 - 10.0).abs() < 1e-6 && (y270 - 22.0).abs() < 1e-6);
    }

    #[test]
    fn test_resolve_physical_rules_edge_cases_and_validation() {
        let ir = FlatNetlistIR {
            top_module: "top".into(),
            components: vec![],
            nets: vec![
                FlatNet {
                    name: "N_A".into(),
                    pads: vec![],
                    width: None,
                    current: None,
                    netclass: Some("BUS".into()),
                    diffpair: None,
                },
                FlatNet {
                    name: "N_B".into(),
                    pads: vec![],
                    width: None,
                    current: None,
                    netclass: Some("BUS".into()),
                    diffpair: None,
                },
                FlatNet {
                    name: "N_SOLO".into(),
                    pads: vec![],
                    width: None,
                    current: None,
                    netclass: Some("SOLO".into()),
                    diffpair: None,
                },
                FlatNet {
                    name: "DP1_P".into(),
                    pads: vec![],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: Some("DP1".into()),
                },
                FlatNet {
                    name: "DP1_N".into(),
                    pads: vec![],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: Some("DP1".into()),
                },
                FlatNet {
                    name: "DP2_P".into(),
                    pads: vec![],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: Some("DP2".into()),
                },
                FlatNet {
                    name: "DP2_N".into(),
                    pads: vec![],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: Some("DP2".into()),
                },
                FlatNet {
                    name: "MCU.RP_USB_D_P".into(),
                    pads: vec![],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: Some("RP_USB_D".into()),
                },
                FlatNet {
                    name: "MCU.RP_USB_D_N".into(),
                    pads: vec![],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: Some("RP_USB_D".into()),
                },
            ],
            nearby_groups: vec![],
            join_nodes: vec![],
            diffpairs: vec![
                DiffPair {
                    name: "DP1".into(),
                    positive_net: "DP1_P".into(),
                    negative_net: "DP1_N".into(),
                },
                DiffPair {
                    name: "DP2".into(),
                    positive_net: "DP2_P".into(),
                    negative_net: "DP2_N".into(),
                },
                DiffPair {
                    name: "RP_USB_D".into(),
                    positive_net: "MCU.RP_USB_D_P".into(),
                    negative_net: "MCU.RP_USB_D_N".into(),
                },
            ],
        };

        // 1. Valid combined length (min + max + mil), explicit nets, skew in mil,
        //    diffpair with pad_escape/max_uncoupled (#26), strict diffpair without escapes,
        //    and hierarchical <scope>.<pair> lookup when bare name is unique (#25).
        let mut rules_ok = kinema_syntax::project::RulesSection::default();
        rules_ok.length.insert(
            "explicit_mil".into(),
            kinema_syntax::project::LengthRuleConfig {
                netclass: None,
                nets: vec!["N_A".into(), "N_B".into()],
                exclude: vec![],
                min: Some("100mil".into()),
                max: Some("500mil".into()),
            },
        );
        rules_ok.skew.insert(
            "bus_skew".into(),
            kinema_syntax::project::SkewRuleConfig {
                netclass: Some("BUS".into()),
                nets: vec![],
                exclude: vec![],
                max: "50mil".into(),
            },
        );
        rules_ok.diffpair.insert(
            "all_dp".into(),
            kinema_syntax::project::DiffPairRuleConfig {
                pair: None,
                pairs: vec!["DP1".into(), "DP2".into()],
                min_width: Some("0.2mm".into()),
                max_width: Some("0.3mm".into()),
                min_gap: Some("0.15mm".into()),
                max_gap: Some("0.25mm".into()),
                max_skew: Some("0.5mm".into()),
                pad_escape: Some("1.5mm".into()),
                max_uncoupled: Some("0.5mm".into()),
            },
        );
        rules_ok.diffpair.insert(
            "scoped_strict".into(),
            kinema_syntax::project::DiffPairRuleConfig {
                pair: Some("MCU.RP_USB_D".into()),
                pairs: vec![],
                min_width: Some("0.18mm".into()),
                max_width: Some("0.22mm".into()),
                min_gap: Some("0.12mm".into()),
                max_gap: Some("0.18mm".into()),
                max_skew: None,
                pad_escape: None,
                max_uncoupled: None,
            },
        );
        rules_ok.diffpair.insert(
            "equiv_only_max_gap".into(),
            kinema_syntax::project::DiffPairRuleConfig {
                pair: Some("DP1".into()),
                pairs: vec![],
                min_width: None,
                max_width: None,
                min_gap: None,
                max_gap: Some("0.5mm".into()),
                max_skew: None,
                pad_escape: Some("2mm".into()),
                max_uncoupled: Some("2mm".into()),
            },
        );

        let dru = generate_kicad_dru_with_rules(&ir, Some(&rules_ok)).expect("valid rules must generate dru");
        assert!(dru.contains("(constraint length (min 100mil) (max 500mil))"));
        assert!(dru.contains("A.NetName == 'N_A' || A.NetName == 'N_B'"));
        assert!(dru.contains("(constraint skew (max 50mil))"));
        assert!(dru.contains("(rule \"diffpair_all_dp_DP1\""));
        assert!(dru.contains("(rule \"diffpair_all_dp_DP2\""));
        assert!(dru.contains("(constraint skew (max 0.5mm))"));
        // With pad_escape/max_uncoupled, diffpair_all_dp emits min_gap + skew but NOT max_gap or track_width
        assert!(dru.contains("(constraint diff_pair_gap (min 0.15mm))"));
        assert!(!dru.contains("(max 0.25mm)"));
        assert!(!dru.contains("(min 0.2mm) (max 0.3mm)"));
        // Without pad_escape/max_uncoupled, scoped_strict emits full track_width + diff_pair_gap (min ...) (max ...)
        assert!(dru.contains("(rule \"diffpair_scoped_strict\""));
        assert!(dru.contains("A.NetName == 'MCU.RP_USB_D_P' || A.NetName == 'MCU.RP_USB_D_N'"));
        assert!(dru.contains("(constraint track_width (min 0.18mm) (max 0.22mm))"));
        assert!(dru.contains("(constraint diff_pair_gap (min 0.12mm) (max 0.18mm))"));
        // Rule with only max_gap + pad_escape must not emit an empty (rule ...) block
        assert!(!dru.contains("diffpair_equiv_only_max_gap"));

        // 2. Comprehensive invalid rule diagnostics
        let mut rules_bad = kinema_syntax::project::RulesSection::default();
        rules_bad.length.insert(
            "min_gt_max".into(),
            kinema_syntax::project::LengthRuleConfig {
                netclass: Some("BUS".into()),
                min: Some("20mm".into()),
                max: Some("10mm".into()),
                ..Default::default()
            },
        );
        rules_bad.length.insert(
            "empty_after_exclude".into(),
            kinema_syntax::project::LengthRuleConfig {
                netclass: Some("SOLO".into()),
                exclude: vec!["N_SOLO".into()],
                max: Some("10mm".into()),
                ..Default::default()
            },
        );
        rules_bad.length.insert(
            "unknown_exclude".into(),
            kinema_syntax::project::LengthRuleConfig {
                netclass: Some("BUS".into()),
                exclude: vec!["TYPO_NET".into()],
                max: Some("10mm".into()),
                ..Default::default()
            },
        );
        rules_bad.skew.insert(
            "too_few_skew".into(),
            kinema_syntax::project::SkewRuleConfig {
                nets: vec!["N_A".into(), "N_A".into()],
                max: "1mm".into(),
                ..Default::default()
            },
        );
        rules_bad.diffpair.insert(
            "bad_dp".into(),
            kinema_syntax::project::DiffPairRuleConfig {
                pair: Some("UNKNOWN_PAIR".into()),
                min_width: Some("0.4mm".into()),
                max_width: Some("0.2mm".into()),
                min_gap: Some("0.3mm".into()),
                max_gap: Some("0.1mm".into()),
                ..Default::default()
            },
        );
        rules_bad.diffpair.insert(
            "empty_dp".into(),
            kinema_syntax::project::DiffPairRuleConfig {
                pair: Some("DP1".into()),
                ..Default::default()
            },
        );

        let errs = resolve_physical_rules(&ir, Some(&rules_bad)).expect_err("invalid rules must fail");
        let joined = errs.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n");
        assert!(joined.contains("cannot exceed max"), "missing min>max error: {}", joined);
        assert!(joined.contains("matched no nets after exclusions"), "missing empty-after-exclude: {}", joined);
        assert!(joined.contains("TYPO_NET"), "missing unknown exclude: {}", joined);
        assert!(joined.contains("at least 2 distinct nets"), "missing <2 skew nets: {}", joined);
        assert!(joined.contains("UNKNOWN_PAIR"), "missing unknown diffpair: {}", joined);
        assert!(joined.contains("min_width") && joined.contains("min_gap"), "missing inverted bounds: {}", joined);
        assert!(joined.contains("must specify at least one"), "missing empty diffpair constraints: {}", joined);
    }

    #[test]
    fn test_sync_board_in_place_updates_bcu_flip_net_codes_and_named_style() {
        let temp_dir = std::env::temp_dir().join(format!("kinema_sync_unit_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(temp_dir.join("lib.pretty")).unwrap();
        std::fs::write(
            temp_dir.join("lib.pretty/PKG_NEW.kicad_mod"),
            r#"(footprint "PKG_NEW"
  (version 20241229)
  (layer "F.Cu")
  (pad "1" smd rect (at -1 2) (size 0.5 0.5) (layers "F.Cu" "F.Paste" "F.Mask"))
  (pad "2" smd rect (at 1 -2) (size 0.5 0.5) (layers "F.Cu" "F.Paste" "F.Mask"))
  (pad "" np_thru_hole circle (at 0 0) (size 1 1) (drill 0.8) (layers "*.Cu"))
)
"#,
        )
        .unwrap();

        let resolver = FootprintResolver::new(None, vec![temp_dir.clone()]);

        let ir = FlatNetlistIR {
            top_module: "top".into(),
            components: vec![
                // R1: in-place update (renumbered from R_OLD, legacy fp_text, dnp cleared, mpn removed, pad 2 net changed)
                FlatComponent {
                    path: "R1".into(),
                    module_name: "R".into(),
                    identity_key: "u-r1".into(),
                    uuid: "u-r1".into(),
                    refdes: "R1".into(),
                    prefix: "R".into(),
                    footprint: "lib:PKG_OLD".into(),
                    mpn: None,
                    value: Some("4.7k".into()),
                    dnp: false,
                    properties: Default::default(),
                    pads: vec![
                        ComponentPad {
                            component_path: "R1".into(),
                            component_ref: "R1".into(),
                            pad_number: "1".into(),
                            port_name: "A".into(),
                            etype: "passive".into(),
                            decouple_required: false,
                        },
                        ComponentPad {
                            component_path: "R1".into(),
                            component_ref: "R1".into(),
                            pad_number: "2".into(),
                            port_name: "B".into(),
                            etype: "passive".into(),
                            decouple_required: false,
                        },
                    ],
                },
                // R2: B.Cu rotated footprint replacement (PKG_OLD -> PKG_NEW)
                FlatComponent {
                    path: "R2".into(),
                    module_name: "R".into(),
                    identity_key: "u-r2".into(),
                    uuid: "u-r2".into(),
                    refdes: "R2".into(),
                    prefix: "R".into(),
                    footprint: "lib:PKG_NEW".into(),
                    mpn: Some("NEW-MPN".into()),
                    value: Some("1k".into()),
                    dnp: true,
                    properties: Default::default(),
                    pads: vec![
                        ComponentPad {
                            component_path: "R2".into(),
                            component_ref: "R2".into(),
                            pad_number: "1".into(),
                            port_name: "A".into(),
                            etype: "passive".into(),
                            decouple_required: false,
                        },
                        ComponentPad {
                            component_path: "R2".into(),
                            component_ref: "R2".into(),
                            pad_number: "2".into(),
                            port_name: "B".into(),
                            etype: "passive".into(),
                            decouple_required: false,
                        },
                    ],
                },
                // R3: adopted from untracked footprint (no tstamp/path)
                FlatComponent {
                    path: "R3".into(),
                    module_name: "R".into(),
                    identity_key: "u-r3".into(),
                    uuid: "u-r3".into(),
                    refdes: "R3".into(),
                    prefix: "R".into(),
                    footprint: "lib:PKG_OLD".into(),
                    mpn: None,
                    value: Some("100".into()),
                    dnp: false,
                    properties: Default::default(),
                    pads: vec![
                        ComponentPad {
                            component_path: "R3".into(),
                            component_ref: "R3".into(),
                            pad_number: "1".into(),
                            port_name: "A".into(),
                            etype: "passive".into(),
                            decouple_required: false,
                        },
                    ],
                },
            ],
            nets: vec![
                FlatNet {
                    name: "VCC".into(),
                    pads: vec![
                        ComponentPad {
                            component_path: "R1".into(),
                            component_ref: "R1".into(),
                            pad_number: "1".into(),
                            port_name: "A".into(),
                            etype: "passive".into(),
                            decouple_required: false,
                        },
                        ComponentPad {
                            component_path: "R2".into(),
                            component_ref: "R2".into(),
                            pad_number: "1".into(),
                            port_name: "A".into(),
                            etype: "passive".into(),
                            decouple_required: false,
                        },
                    ],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: None,
                },
                FlatNet {
                    name: "NEW_NET".into(),
                    pads: vec![
                        ComponentPad {
                            component_path: "R1".into(),
                            component_ref: "R1".into(),
                            pad_number: "2".into(),
                            port_name: "B".into(),
                            etype: "passive".into(),
                            decouple_required: false,
                        },
                        ComponentPad {
                            component_path: "R3".into(),
                            component_ref: "R3".into(),
                            pad_number: "1".into(),
                            port_name: "A".into(),
                            etype: "passive".into(),
                            decouple_required: false,
                        },
                    ],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: None,
                },
            ],
            nearby_groups: vec![],
            join_nodes: vec![],
            diffpairs: vec![],
        };

        // Board has VCC at net code 3 and OLD_REMOVED at net code 2 (with routed track on code 2 and code 3!)
        let existing_pcb = r#"(kicad_pcb (version 20241229) (generator "pcbnew")
  (setup (pad_to_mask_clearance 0))
  (net 0 "")
  (net 2 "OLD_REMOVED")
  (net 3 "VCC")
  (footprint "lib:PKG_OLD" (layer "F.Cu")
    (tstamp "u-r1")
    (at 20 30 180)
    (fp_text reference "R_OLD" (at 0 -1 0) (layer "F.SilkS"))
    (fp_text value "10k" (at 0 1 0) (layer "F.Fab"))
    (property "mpn" "OLD-MPN")
    (property "dnp" "")
    (attr smd dnp)
    (pad "1" smd rect (at -1 0) (size 0.5 0.5) (net 3 "VCC"))
    (pad "2" smd rect (at 1 0) (size 0.5 0.5) (net 2 "OLD_REMOVED"))
  )
  (footprint "lib:PKG_OLD" (layer "B.Cu")
    (tstamp "u-r2")
    (at 50 60 270)
    (property "Reference" "R2")
    (property "Value" "1k")
    (pad "1" smd rect (at -1 0) (size 0.5 0.5) (net 3 "VCC"))
    (pad "2" smd rect (at 1 0) (size 0.5 0.5) (net 2 "OLD_REMOVED"))
  )
  (footprint "lib:PKG_OLD" (layer "F.Cu")
    (at 80 90)
    (property "Reference" "R3")
    (property "Value" "100")
    (pad "1" smd rect (at 0 0) (size 0.5 0.5) (net 2 "OLD_REMOVED"))
  )
  (segment (start 19 30) (end 10 30) (width 0.2) (layer "F.Cu") (net 2))
  (segment (start 21 30) (end 30 30) (width 0.2) (layer "F.Cu") (net 3))
)
"#;

        let out = sync_board(&ir, Some(existing_pcb), "board.kicad_pcb", &resolver, false);
        assert!(out.plan.ok(), "sync must succeed: {:?}", out.plan.errors);
        assert_eq!(out.plan.updated.len(), 2, "R1 and untracked R3 updated in place: {:?}", out.plan.updated);
        assert_eq!(out.plan.replaced.len(), 1, "R2 replaced: {:?}", out.plan.replaced);
        assert!(out.plan.stale_connections.iter().any(|s| s.reason == "net-removed" && s.net == "OLD_REMOVED"));
        assert!(out.plan.stale_connections.iter().any(|s| s.reason == "pad-net-changed" && s.component_ref.as_deref() == Some("R1")));

        let new_text = out.board_content.as_deref().unwrap();
        let net_codes = sync::list_board_nets(new_text).unwrap();
        assert_eq!(net_codes.get("VCC"), Some(&3), "surviving net VCC must keep code 3");
        assert_ne!(net_codes.get("NEW_NET"), Some(&2), "NEW_NET must not reuse code 2 still used by stale copper");

        let parsed = parse_kicad_pcb(new_text).unwrap();
        let r1 = parsed.footprints.iter().find(|f| f.refdes == "R1").unwrap();
        assert_eq!(r1.value, "4.7k");
        assert!(!r1.dnp, "dnp must be cleared from both attr and property");
        assert_eq!(r1.mpn, None, "mpn must be removed");
        assert_eq!(r1.x, 20.0);
        assert_eq!(r1.y, 30.0);
        assert_eq!(r1.rotation, 180.0);

        let r2 = parsed.footprints.iter().find(|f| f.refdes == "R2").unwrap();
        assert_eq!(r2.layer, "B.Cu", "replaced B.Cu footprint must remain on B.Cu");
        assert_eq!(r2.rotation, 270.0, "replaced B.Cu footprint must keep rotation");
        assert!(r2.dnp, "dnp must be set on R2");
        assert_eq!(r2.mpn.as_deref(), Some("NEW-MPN"));
        let r2_p1 = r2.pads.iter().find(|p| p.pad_number == "1").unwrap();
        assert!(r2_p1.layers.iter().any(|l| l == "B.Cu"), "flipped pad must move to B.Cu: {:?}", r2_p1.layers);
        assert_eq!(r2_p1.local_y, -2.0, "flipped pad local_y must be mirrored");
        let r2_mech = r2.pads.iter().find(|p| p.pad_number.is_empty()).unwrap();
        assert!(r2_mech.net_name.is_empty(), "mechanical np_thru_hole pad must remain unconnected");

        let r3 = parsed.footprints.iter().find(|f| f.refdes == "R3").unwrap();
        assert_eq!(r3.tstamp, "u-r3", "adopted untracked footprint must receive canonical UUID");
        assert_eq!(r3.x, 80.0);

        // Second sync on already-synced board must be a clean no-op
        let out2 = sync_board(&ir, Some(new_text), "board.kicad_pcb", &resolver, false);
        assert!(out2.plan.ok());
        assert!(!out2.plan.changed, "second sync must be a no-op: {:?}", out2.plan);

        // Test KiCad 10 NetStyle::Named board sync preserves named format
        let named_pcb = r#"(kicad_pcb (version 20241001) (generator "kicad_10")
  (net 0 "")
  (net "VCC")
  (footprint "lib:PKG_OLD" (layer "F.Cu")
    (tstamp "u-r1")
    (at 10 10)
    (property "Reference" "R1")
    (property "Value" "4.7k")
    (property "Footprint" "lib:PKG_OLD")
    (pad "1" smd rect (at -1 0) (size 0.5 0.5) (net "VCC"))
    (pad "2" smd rect (at 1 0) (size 0.5 0.5) (net ""))
  )
)
"#;
        let named_ir = FlatNetlistIR {
            top_module: "top".into(),
            components: vec![ir.components[0].clone()],
            nets: vec![
                FlatNet {
                    name: "VCC".into(),
                    pads: vec![ir.components[0].pads[0].clone()],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: None,
                },
                FlatNet {
                    name: "NEW_NET".into(),
                    pads: vec![ir.components[0].pads[1].clone()],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: None,
                },
            ],
            nearby_groups: vec![],
            join_nodes: vec![],
            diffpairs: vec![],
        };
        let named_out = sync_board(&named_ir, Some(named_pcb), "named.kicad_pcb", &resolver, false);
        assert!(named_out.plan.ok());
        let named_text = named_out.board_content.as_deref().unwrap();
        assert!(named_text.contains("(net \"NEW_NET\")"), "KiCad 10 named net style must be preserved: {}", named_text);

        // Test duplicate untracked reference conflict aborts without output
        let dup_untracked = r#"(kicad_pcb (version 20241229) (generator "test")
  (net 0 "")
  (footprint "lib:PKG_OLD" (layer "F.Cu") (at 10 10) (property "Reference" "R3"))
  (footprint "lib:PKG_OLD" (layer "F.Cu") (at 20 20) (property "Reference" "R3"))
)
"#;
        let dup_out = sync_board(&ir, Some(dup_untracked), "dup.kicad_pcb", &resolver, false);
        assert!(!dup_out.plan.ok());
        assert!(dup_out.board_content.is_none());
        assert!(dup_out.plan.errors.iter().any(|e| e.kind == "conflicting-mapping"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_issue24_kicad10_inline_named_sync_and_upgrade_roundtrip() {
        let temp_dir =
            std::env::temp_dir().join(format!("kinema_kicad10_sync_unit_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(temp_dir.join("lib.pretty")).unwrap();
        std::fs::write(
            temp_dir.join("lib.pretty/TP_1mm.kicad_mod"),
            r#"(footprint "TP_1mm"
  (version 20241229)
  (layer "F.Cu")
  (property "Reference" "REF**" (at 0 -1.5 0) (layer "F.SilkS"))
  (property "Value" "TP_1mm" (at 0 1.5 0) (layer "F.Fab"))
  (property "Footprint" "" (at 0 0 0) (layer "F.Fab") (hide yes))
  (pad "1" smd circle (at 0 0) (size 1 1) (layers "F.Cu" "F.Mask"))
)
"#,
        )
        .unwrap();

        let resolver = FootprintResolver::new(None, vec![temp_dir.clone()]);

        // Authentic KiCad 10 (version 20260206) board:
        // - NO top-level (net ...) declarations
        // - NO (property "Footprint" ...) on footprints
        // - (uuid ...) + (path "/...") on footprints
        // - Inline (net "NAME") on pads and segments
        let kicad10_pcb = r#"(kicad_pcb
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
	(footprint "lib:MCU_QFN"
		(layer "F.Cu")
		(uuid "aaaa1111-1111-4111-8111-111111111111")
		(at 50 50 0)
		(property "Reference" "U1" (at 0 -3 0) (layer "F.SilkS"))
		(property "Value" "RP2350B" (at 0 3 0) (layer "F.Fab"))
		(path "/aaaa1111-1111-4111-8111-111111111111")
		(pad "1" smd rect (at -1 0) (size 0.5 0.5) (layers "F.Cu" "F.Mask") (net "VCC"))
		(pad "2" smd rect (at 1 0) (size 0.5 0.5) (layers "F.Cu" "F.Mask") (net "MCU.GPIO31"))
		(pad "3" smd rect (at 2 0) (size 0.5 0.5) (layers "F.Cu" "F.Mask"))
	)
	(footprint "lib:TP_1mm"
		(layer "F.Cu")
		(uuid "bbbb2222-2222-4222-8222-222222222222")
		(at 60 50 0)
		(property "Reference" "TP1" (at 0 -2 0) (layer "F.SilkS"))
		(property "Value" "TP" (at 0 2 0) (layer "F.Fab"))
		(path "/bbbb2222-2222-4222-8222-222222222222")
		(pad "1" smd circle (at 0 0) (size 1 1) (layers "F.Cu" "F.Mask") (net "MCU.GPIO31"))
	)
	(segment (start 51 50) (end 60 50) (width 0.2) (layer "F.Cu") (net "MCU.GPIO31"))
)
"#;

        let u1_comp = FlatComponent {
            path: "MCU.U1".into(),
            module_name: "RP2350B".into(),
            identity_key: "u1".into(),
            uuid: "aaaa1111-1111-4111-8111-111111111111".into(),
            refdes: "U1".into(),
            prefix: "U".into(),
            footprint: "lib:MCU_QFN".into(),
            mpn: None,
            value: Some("RP2350B".into()),
            dnp: false,
            properties: Default::default(),
            pads: vec![
                ComponentPad {
                    component_path: "MCU.U1".into(),
                    component_ref: "U1".into(),
                    pad_number: "1".into(),
                    port_name: "VCC".into(),
                    etype: "power_in".into(),
                    decouple_required: false,
                },
                ComponentPad {
                    component_path: "MCU.U1".into(),
                    component_ref: "U1".into(),
                    pad_number: "2".into(),
                    port_name: "GPIO31".into(),
                    etype: "bidirectional".into(),
                    decouple_required: false,
                },
                ComponentPad {
                    component_path: "MCU.U1".into(),
                    component_ref: "U1".into(),
                    pad_number: "3".into(),
                    port_name: "GPIO32".into(),
                    etype: "bidirectional".into(),
                    decouple_required: false,
                },
            ],
        };
        let tp1_comp = FlatComponent {
            path: "MCU.TP1".into(),
            module_name: "TP".into(),
            identity_key: "tp1".into(),
            uuid: "bbbb2222-2222-4222-8222-222222222222".into(),
            refdes: "TP1".into(),
            prefix: "TP".into(),
            footprint: "lib:TP_1mm".into(),
            mpn: None,
            value: Some("TP".into()),
            dnp: false,
            properties: Default::default(),
            pads: vec![ComponentPad {
                component_path: "MCU.TP1".into(),
                component_ref: "TP1".into(),
                pad_number: "1".into(),
                port_name: "P".into(),
                etype: "passive".into(),
                decouple_required: false,
            }],
        };

        let matching_ir = FlatNetlistIR {
            top_module: "top".into(),
            components: vec![u1_comp.clone(), tp1_comp.clone()],
            nets: vec![
                FlatNet {
                    name: "VCC".into(),
                    pads: vec![u1_comp.pads[0].clone()],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: None,
                },
                FlatNet {
                    name: "MCU.GPIO31".into(),
                    pads: vec![u1_comp.pads[1].clone(), tp1_comp.pads[0].clone()],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: None,
                },
            ],
            nearby_groups: vec![],
            join_nodes: vec![],
            diffpairs: vec![],
        };

        // 1. Up-to-date KiCad 10 board must be a complete no-op (no net diff, no Footprint property churn)
        let noop = sync_board(&matching_ir, Some(kicad10_pcb), "board.kicad_pcb", &resolver, true);
        assert!(noop.plan.ok(), "errors: {:?}", noop.plan.errors);
        assert!(!noop.plan.changed, "up-to-date KiCad 10 board must report changed=false: {:?}", noop.plan);
        assert!(noop.plan.nets_added.is_empty(), "nets_added must be empty: {:?}", noop.plan.nets_added);
        assert!(noop.plan.nets_removed.is_empty(), "nets_removed must be empty: {:?}", noop.plan.nets_removed);
        assert!(noop.plan.updated.is_empty(), "updated must be empty (no Footprint churn): {:?}", noop.plan.updated);

        // 2. Removing TP1 & net MCU.GPIO31 must detect nets_removed & net-removed stale copper without emitting top-level (net ...)
        let removed_ir = FlatNetlistIR {
            top_module: "top".into(),
            components: vec![u1_comp.clone()],
            nets: vec![FlatNet {
                name: "VCC".into(),
                pads: vec![u1_comp.pads[0].clone()],
                width: None,
                current: None,
                netclass: None,
                diffpair: None,
            }],
            nearby_groups: vec![],
            join_nodes: vec![],
            diffpairs: vec![],
        };
        let rem = sync_board(&removed_ir, Some(kicad10_pcb), "board.kicad_pcb", &resolver, false);
        assert!(rem.plan.ok(), "errors: {:?}", rem.plan.errors);
        assert_eq!(rem.plan.removed.len(), 1);
        assert_eq!(rem.plan.nets_removed, vec!["MCU.GPIO31".to_string()]);
        assert!(
            rem.plan.stale_connections.iter().any(|s| s.reason == "net-removed" && s.net == "MCU.GPIO31"),
            "must surface net-removed stale copper on KiCad 10 board: {:?}",
            rem.plan.stale_connections
        );
        let rem_text = rem.board_content.as_deref().unwrap();
        let rem_sexpr = sexpr::parse_sexpr(rem_text).unwrap();
        assert!(
            rem_sexpr.find_children("net").is_empty(),
            "must NOT inject top-level (net ...) declarations on KiCad 10 board:\n{}",
            rem_text
        );
        assert!(
            !rem_text.contains("(property \"Footprint\""),
            "must NOT inject (property \"Footprint\" ...) on KiCad 10 board:\n{}",
            rem_text
        );
        assert!(
            rem_text.contains("(net \"VCC\")"),
            "pads must keep inline named (net \"VCC\") format:\n{}",
            rem_text
        );

        // 3. Adding a new component + simulated `kicad-cli pcb upgrade --force` stripping (property "Footprint" ...)
        let tp2_comp = FlatComponent {
            path: "MCU.TP2".into(),
            module_name: "TP".into(),
            identity_key: "tp2".into(),
            uuid: "cccc3333-3333-4333-8333-333333333333".into(),
            refdes: "TP2".into(),
            prefix: "TP".into(),
            footprint: "lib:TP_1mm".into(),
            mpn: None,
            value: Some("TP".into()),
            dnp: false,
            properties: Default::default(),
            pads: vec![ComponentPad {
                component_path: "MCU.TP2".into(),
                component_ref: "TP2".into(),
                pad_number: "1".into(),
                port_name: "P".into(),
                etype: "passive".into(),
                decouple_required: false,
            }],
        };
        let added_ir = FlatNetlistIR {
            top_module: "top".into(),
            components: vec![u1_comp.clone(), tp2_comp.clone()],
            nets: vec![
                FlatNet {
                    name: "VCC".into(),
                    pads: vec![u1_comp.pads[0].clone()],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: None,
                },
                FlatNet {
                    name: "MCU.GPIO32".into(),
                    pads: vec![u1_comp.pads[2].clone(), tp2_comp.pads[0].clone()],
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: None,
                },
            ],
            nearby_groups: vec![],
            join_nodes: vec![],
            diffpairs: vec![],
        };
        let add_out = sync_board(&added_ir, Some(rem_text), "board.kicad_pcb", &resolver, false);
        assert!(add_out.plan.ok());
        assert_eq!(add_out.plan.added.len(), 1);
        let add_text = add_out.board_content.as_deref().unwrap();
        assert!(add_text.contains("(path \"/cccc3333-3333-4333-8333-333333333333\")"));
        assert!(add_text.contains("(net \"MCU.GPIO32\")"));

        // Simulate `kicad-cli pcb upgrade --force`: strip any (property "Footprint" ...) and top-level (net ...)
        let mut upgraded = sexpr::parse_sexpr(add_text).unwrap();
        upgraded.remove_children("net");
        if let Some(children) = upgraded.as_list_mut() {
            for child in children.iter_mut().skip(1) {
                if child.tag() == Some("footprint") {
                    if let Some(fp_items) = child.as_list_mut() {
                        let mut i = 0;
                        fp_items.retain(|n| {
                            let keep = i == 0
                                || !n.as_list().is_some_and(|sub| {
                                    sub.first().and_then(|s| s.as_str()) == Some("property")
                                        && sub.get(1).and_then(|s| s.as_str()) == Some("Footprint")
                                });
                            i += 1;
                            keep
                        });
                    }
                }
            }
            // Also drop the stale MCU.GPIO31 segment to test clean post-upgrade idempotency
            let mut i = 0;
            children.retain(|n| {
                let keep = i == 0 || n.tag() != Some("segment");
                i += 1;
                keep
            });
        }
        let upgraded_text = sexpr::format_sexpr(&upgraded);

        let roundtrip = sync_board(&added_ir, Some(&upgraded_text), "board.kicad_pcb", &resolver, true);
        assert!(roundtrip.plan.ok());
        assert!(
            !roundtrip.plan.changed,
            "sync -> upgrade -> sync --dry-run must report zero changes: {:?}",
            roundtrip.plan
        );
        assert!(roundtrip.plan.updated.is_empty());
        assert!(roundtrip.plan.nets_added.is_empty());
        assert!(roundtrip.plan.nets_removed.is_empty());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
