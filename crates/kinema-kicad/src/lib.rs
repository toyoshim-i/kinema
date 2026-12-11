pub mod footprint;
pub mod netlist;
pub mod pcb_parser;
pub mod rules_gen;

pub use footprint::{
    parse_kicad_mod, FootprintInfo, FootprintResolveError, FootprintResolver, FootprintResolverOptions,
    FpLibTable,
};
pub use netlist::generate_kicad_netlist;
pub use pcb_parser::{parse_kicad_pcb, PcbBoard, PcbFootprint, PcbPad, PcbParser};
pub use rules_gen::{
    generate_kicad_dru, generate_kicad_pro, merge_kicad_pro, merge_kicad_pro_with_rules,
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
                clearance: None,
                track_width: Some("0.18mm".into()),
                via_diameter: None,
                via_drill: None,
            }),
            min_clearance: None,
            min_track_width: None,
            min_via_diameter: None,
            min_via_drill: None,
            min_hole_to_hole: None,
            min_copper_edge_clearance: Some("0.35mm".into()),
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
}
