pub mod checker;
pub mod physical;

pub use checker::{check_equivalence, check_equivalence_with_rules};
pub use physical::{
    check_ir_diffpair_polarity, compute_net_route_stats, validate_rules_config, NetRouteStats,
};

#[cfg(test)]
mod tests {
    use super::*;
    use kinema_lint::codes;
    use kinema_elab::ir::*;
    use kinema_kicad::pcb_parser::*;
    use kinema_lint::diagnostic::*;

    fn sample_ir() -> FlatNetlistIR {
        FlatNetlistIR {
            top_module: "timer_core".into(),
            components: vec![
                FlatComponent {
                    path: "U1".into(),
                    module_name: "NE555".into(),
                    identity_key: "a3f9".into(),
                    uuid: "a3f9-uuid".into(),
                    refdes: "U1".into(),
                    prefix: "U".into(),
                    footprint: "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm".into(),
                    mpn: Some("NE555DR".into()),
                    value: None,
                    dnp: false,
                    properties: Default::default(),
                    pads: vec![
                        ComponentPad {
                            component_path: "U1".into(),
                            component_ref: "U1".into(),
                            pad_number: "7".into(),
                            port_name: "DIS".into(),
                            etype: "open_collector".into(),
                            decouple_required: false,
                        },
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
                FlatComponent {
                    path: "R1".into(),
                    module_name: "R".into(),
                    identity_key: "r1-key".into(),
                    uuid: "r1-uuid".into(),
                    refdes: "R1".into(),
                    prefix: "R".into(),
                    footprint: "Resistor_SMD:R_0603_1608Metric".into(),
                    mpn: None,
                    value: Some("10k".into()),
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
            ],
            nets: vec![
                FlatNet {
                    name: "DIS".into(),
                    pads: vec![
                        ComponentPad {
                            component_path: "U1".into(),
                            component_ref: "U1".into(),
                            pad_number: "7".into(),
                            port_name: "DIS".into(),
                            etype: "open_collector".into(),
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
                    width: None,
                    current: None,
                    netclass: None,
                    diffpair: None,
                },
            ],
            nearby_groups: vec![],
            join_nodes: vec![],
            diffpairs: vec![],
        }
    }

    #[test]
    fn test_equiv_matching_board() {
        let ir = sample_ir();
        let pcb_content = r#"
(kicad_pcb (version 20240108) (generator "test")
  (net 1 "DIS")
  (footprint "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm"
    (tstamp "a3f9-uuid")
    (property "Reference" "U1")
    (property "Value" "NE555DR")
    (property "mpn" "NE555DR")
    (pad "7" smd rect (net 1 "DIS"))
  )
  (footprint "Resistor_SMD:R_0603_1608Metric"
    (tstamp "r1-uuid")
    (property "Reference" "R1")
    (property "Value" "10k")
    (pad "2" smd rect (net 1 "DIS"))
  )
)
"#;
        let board = parse_kicad_pcb(pcb_content).expect("parse pcb");
        let report = check_equivalence(&ir, &board);
        assert!(report.ok, "Equivalence should succeed on matching board: {:?}", report.diagnostics);
    }

    #[test]
    fn test_equiv_component_missing() {
        let ir = sample_ir();
        // PCB is missing R1; an unrelated board_only mounting hole must not trigger the hint
        let pcb_content = r#"
(kicad_pcb (version 20240108) (generator "test")
  (net 1 "DIS")
  (footprint "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm"
    (tstamp "a3f9-uuid")
    (property "Reference" "U1")
    (pad "7" smd rect (net 1 "DIS"))
  )
  (footprint "MountingHole:MH_3.2mm"
    (tstamp "mh-uuid")
    (attr board_only)
    (property "Reference" "H1")
  )
)
"#;
        let board = parse_kicad_pcb(pcb_content).expect("parse pcb");
        let report = check_equivalence(&ir, &board);
        assert!(!report.ok);
        let diag = report
            .diagnostics
            .iter()
            .find(|d| d.code == "component-missing")
            .expect("expected component-missing");
        assert!(
            !diag.message.contains("board_only"),
            "unrelated board_only footprint must not trigger hint: {}",
            diag.message
        );
    }

    #[test]
    fn test_equiv_component_missing_board_only_hint() {
        let ir = sample_ir();

        // 1. Matched by UUID / tstamp (even when board refdes differs)
        let pcb_by_uuid = r#"
(kicad_pcb (version 20260206) (generator "test")
  (footprint "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm"
    (tstamp "a3f9-uuid")
    (property "Reference" "U1")
    (property "Value" "NE555DR")
    (property "mpn" "NE555DR")
    (pad "7" smd rect (net "DIS"))
  )
  (footprint "Custom:SWD_Pads_3x1_P2.54mm"
    (tstamp "r1-uuid")
    (attr smd board_only exclude_from_pos_files exclude_from_bom)
    (property "Reference" "TP2")
    (pad "2" smd rect (net "DIS"))
  )
)
"#;
        let board_uuid = parse_kicad_pcb(pcb_by_uuid).expect("parse pcb");
        let report_uuid = check_equivalence(&ir, &board_uuid);
        let diag_uuid = report_uuid
            .diagnostics
            .iter()
            .find(|d| d.code == codes::COMPONENT_MISSING)
            .expect("expected component-missing");
        assert!(
            diag_uuid.message.contains("TP2") && diag_uuid.message.contains("board_only"),
            "expected board_only hint referencing TP2, got: {}",
            diag_uuid.message
        );
        assert!(
            diag_uuid
                .fix
                .as_deref()
                .is_some_and(|f| f.contains("exclude_from_pos_files exclude_from_bom")),
            "expected fix to mention bare-copper attributes, got: {:?}",
            diag_uuid.fix
        );

        // 2. Matched by identity_key via (path "/...")
        let pcb_by_path = pcb_by_uuid
            .replace("(tstamp \"r1-uuid\")", "(tstamp \"different-uuid\")\n    (path \"/r1-key\")");
        let board_path = parse_kicad_pcb(&pcb_by_path).expect("parse pcb");
        let report_path = check_equivalence(&ir, &board_path);
        let diag_path = report_path
            .diagnostics
            .iter()
            .find(|d| d.code == codes::COMPONENT_MISSING)
            .expect("expected component-missing");
        assert!(
            diag_path.message.contains("TP2") && diag_path.message.contains("board_only"),
            "expected board_only hint via path match, got: {}",
            diag_path.message
        );

        // 3. Matched by reference designator when UUID differs
        let pcb_by_ref = pcb_by_uuid
            .replace("(tstamp \"r1-uuid\")", "(tstamp \"different-uuid\")")
            .replace("(property \"Reference\" \"TP2\")", "(property \"Reference\" \"R1\")");
        let board_ref = parse_kicad_pcb(&pcb_by_ref).expect("parse pcb");
        let report_ref = check_equivalence(&ir, &board_ref);
        let diag_ref = report_ref
            .diagnostics
            .iter()
            .find(|d| d.code == codes::COMPONENT_MISSING)
            .expect("expected component-missing");
        assert!(
            diag_ref.message.contains("footprint 'R1'") && diag_ref.message.contains("board_only"),
            "expected board_only hint via refdes match, got: {}",
            diag_ref.message
        );
    }

    #[test]
    fn test_equiv_net_partition_mismatch() {
        let ir = sample_ir();
        // U1 pad 7 is connected to TRIG instead of DIS
        let pcb_content = r#"
(kicad_pcb (version 20240108) (generator "test")
  (net 1 "DIS")
  (net 2 "TRIG")
  (footprint "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm"
    (tstamp "a3f9-uuid")
    (property "Reference" "U1")
    (pad "7" smd rect (net 2 "TRIG"))
  )
  (footprint "Resistor_SMD:R_0603_1608Metric"
    (tstamp "r1-uuid")
    (property "Reference" "R1")
    (property "Value" "10k")
    (pad "2" smd rect (net 1 "DIS"))
  )
)
"#;
        let board = parse_kicad_pcb(pcb_content).expect("parse pcb");
        let report = check_equivalence(&ir, &board);
        assert!(!report.ok);
        assert!(report.diagnostics.iter().any(|d| d.code == "net-partition-mismatch"));
    }

    #[test]
    fn test_equiv_kicad10_board_matching() {
        let ir = sample_ir();
        let pcb_content = r#"
(kicad_pcb (version 20241001) (generator "kicad_10")
  (footprint "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm"
    (tstamp "a3f9-uuid")
    (property "Reference" "U1")
    (property "Value" "NE555DR")
    (property "mpn" "NE555DR")
    (pad "7" smd rect (net "DIS"))
  )
  (footprint "Resistor_SMD:R_0603_1608Metric"
    (tstamp "r1-uuid")
    (property "Reference" "R1")
    (property "Value" "10k")
    (pad "2" smd rect (net "DIS"))
  )
)
"#;
        let board = parse_kicad_pcb(pcb_content).expect("parse pcb");
        let report = check_equivalence(&ir, &board);
        assert!(report.ok, "KiCad 10 board without net numbers must pass equivalence: {:?}", report.diagnostics);
    }

    #[test]
    fn test_equiv_diagnostic_reports_correct_component_and_pads() {
        let ir = sample_ir();
        // In this test, U1 pad 7 is correctly on "DIS", but R1 pad 2 is moved to "OTHER"
        let pcb_content = r#"
(kicad_pcb (version 20241001) (generator "kicad_10")
  (footprint "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm"
    (tstamp "a3f9-uuid")
    (property "Reference" "U1")
    (property "Value" "NE555DR")
    (property "mpn" "NE555DR")
    (pad "7" smd rect (net "DIS"))
  )
  (footprint "Resistor_SMD:R_0603_1608Metric"
    (tstamp "r1-uuid")
    (property "Reference" "R1")
    (property "Value" "10k")
    (pad "2" smd rect (net "OTHER"))
  )
)
"#;
        let board = parse_kicad_pcb(pcb_content).expect("parse pcb");
        let report = check_equivalence(&ir, &board);
        assert!(!report.ok);
        let diag = report.diagnostics.iter().find(|d| d.code == "net-partition-mismatch").expect("must have net-partition-mismatch");
        // Verify location is None (omitted in JSON)
        assert!(diag.location.is_none(), "Equivalence diagnostic location must be None/omitted, got: {:?}", diag.location);
        // Verify it reports the missing pad R1.2, NOT blaming U1
        assert!(diag.message.contains("R1.2") || diag.message.contains("R1"), "Message should mention R1 or R1.2, got: {}", diag.message);
        assert!(!diag.message.contains("Pads of U1 expected on net"), "Must not falsely blame U1: {}", diag.message);
    }

    #[test]
    fn test_equiv_nc_pad_connected() {
        let mut ir = sample_ir();
        ir.components[0].pads.push(ComponentPad {
            component_path: "U1".into(),
            component_ref: "U1".into(),
            pad_number: "5".into(),
            port_name: "CTRL".into(),
            etype: "no_connect".into(),
            decouple_required: false,
        });
        let pcb_content = r#"
(kicad_pcb (version 20241001) (generator "kicad_10")
  (footprint "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm"
    (tstamp "a3f9-uuid")
    (property "Reference" "U1")
    (property "Value" "NE555DR")
    (property "mpn" "NE555DR")
    (pad "7" smd rect (net "DIS"))
    (pad "5" smd rect (net "GND"))
  )
  (footprint "Resistor_SMD:R_0603_1608Metric"
    (tstamp "r1-uuid")
    (property "Reference" "R1")
    (property "Value" "10k")
    (pad "2" smd rect (net "DIS"))
  )
)
"#;
        let board = parse_kicad_pcb(pcb_content).expect("parse pcb");
        let report = check_equivalence(&ir, &board);
        assert!(!report.ok);
        assert!(report.diagnostics.iter().any(|d| d.code == "nc-pad-connected"), "Expected nc-pad-connected diagnostic: {:?}", report.diagnostics);
    }

    #[test]
    fn test_equiv_field_mismatch_mpn() {
        let ir = sample_ir(); // U1 has mpn: Some("NE555DR")
        let pcb_content = r#"
(kicad_pcb (version 20241001) (generator "kicad_10")
  (footprint "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm"
    (tstamp "a3f9-uuid")
    (property "Reference" "U1")
    (property "Value" "NE555DR")
    (property "mpn" "WRONG_MPN")
    (pad "7" smd rect (net "DIS"))
  )
  (footprint "Resistor_SMD:R_0603_1608Metric"
    (tstamp "r1-uuid")
    (property "Reference" "R1")
    (property "Value" "10k")
    (pad "2" smd rect (net "DIS"))
  )
)
"#;
        let board = parse_kicad_pcb(pcb_content).expect("parse pcb");
        let report = check_equivalence(&ir, &board);
        assert!(!report.ok);
        assert!(report.diagnostics.iter().any(|d| d.code == "field-mismatch" && d.message.contains("MPN")), "Expected field-mismatch for MPN: {:?}", report.diagnostics);
    }

    #[test]
    fn test_equiv_diagnostic_json_omits_empty_location() {
        let diag = Diagnostic {
            stage: "equiv".into(),
            code: codes::NET_PARTITION_MISMATCH.into(),
            severity: "error".into(),
            location: None,
            subject: Subject {
                kind: "net".into(),
                name: Some("DIS".into()),
                path: None,
                id: None,
                ref_des: None,
                pad: None,
            },
            related: vec![],
            expected: None,
            actual: None,
            fix: None,
            message: "test".into(),
        };
        let json_str = serde_json::to_string(&diag).unwrap();
        assert!(!json_str.contains("\"location\""), "JSON should not contain location when None: {}", json_str);
    }

    #[test]
    fn test_equiv_net_extra_single_pad() {
        let ir = sample_ir();
        let pcb_content = r#"
(kicad_pcb (version 20241001) (generator "kicad_10")
  (footprint "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm"
    (tstamp "a3f9-uuid")
    (property "Reference" "U1")
    (property "Value" "NE555DR")
    (property "mpn" "NE555DR")
    (pad "7" smd rect (net "DIS"))
    (pad "8" smd rect (net "SINGLE_EXTRA_NET"))
  )
  (footprint "Resistor_SMD:R_0603_1608Metric"
    (tstamp "r1-uuid")
    (property "Reference" "R1")
    (property "Value" "10k")
    (pad "2" smd rect (net "DIS"))
  )
)
"#;
        let board = parse_kicad_pcb(pcb_content).expect("parse pcb");
        let report = check_equivalence(&ir, &board);
        assert!(!report.ok);
        assert!(
            report.diagnostics.iter().any(|d| d.code == "net-extra" && d.message.contains("SINGLE_EXTRA_NET")),
            "1-pad extra net must be detected as net-extra: {:?}",
            report.diagnostics
        );
    }

    #[test]
    fn test_equiv_primary_pcb_net_deterministic_tiebreak() {
        let ir = sample_ir();
        // IR net DIS expects U1.7 and R1.2.
        // On PCB, neither is on DIS. U1.7 is on NET_Z and R1.2 is on NET_A.
        // Both have count 1. Deterministic selection must pick NET_A (alphabetical order).
        let pcb_content = r#"
(kicad_pcb (version 20241001) (generator "kicad_10")
  (footprint "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm"
    (tstamp "a3f9-uuid")
    (property "Reference" "U1")
    (property "Value" "NE555DR")
    (property "mpn" "NE555DR")
    (pad "7" smd rect (net "NET_Z"))
  )
  (footprint "Resistor_SMD:R_0603_1608Metric"
    (tstamp "r1-uuid")
    (property "Reference" "R1")
    (property "Value" "10k")
    (pad "2" smd rect (net "NET_A"))
  )
)
"#;
        let board = parse_kicad_pcb(pcb_content).expect("parse pcb");
        for _ in 0..10 {
            let report = check_equivalence(&ir, &board);
            let diag = report.diagnostics.iter().find(|d| d.code == "net-partition-mismatch").unwrap();
            let actual = diag.actual.as_ref().unwrap();
            assert_eq!(actual["primary_pcb_net"], "NET_A", "Tied candidate nets must deterministically pick NET_A");
        }
    }

    #[test]
    fn test_equiv_field_mismatch_custom_property() {
        let mut ir = sample_ir();
        ir.components[0].properties.insert("LCSC PN".into(), "C546649".into());

        let pcb_content = r#"
(kicad_pcb (version 20241001) (generator "kicad_10")
  (footprint "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm"
    (tstamp "a3f9-uuid")
    (property "Reference" "U1")
    (property "Value" "NE555DR")
    (property "mpn" "NE555DR")
    (property "LCSC PN" "C123456")
    (pad "7" smd rect (net "DIS"))
  )
  (footprint "Resistor_SMD:R_0603_1608Metric"
    (tstamp "r1-uuid")
    (property "Reference" "R1")
    (property "Value" "10k")
    (pad "2" smd rect (net "DIS"))
  )
)
"#;
        let board = parse_kicad_pcb(pcb_content).expect("parse pcb");
        let report = check_equivalence(&ir, &board);
        assert!(!report.ok);
        assert!(
            report.diagnostics.iter().any(|d| d.code == "field-mismatch" && d.message.contains("LCSC PN")),
            "Expected field-mismatch for LCSC PN: {:?}",
            report.diagnostics
        );
    }

    #[test]
    fn test_nearby_distance_rotation_and_opposite_side() {
        let code = r#"
(* prefix = "U", footprint = "IC:QFN" *)
module IC (
    (* pad = "1", etype = "power_in", decouple = "required" *) inout VDD1,
    (* pad = "2", etype = "power_in", decouple = "required" *) inout VDD2,
    (* pad = "3", etype = "power_in" *) inout GND
);
endmodule
(* prefix = "C", footprint = "C:0603" *)
module CAP (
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
    (* id = "u1" *) IC U1 (.VDD1(U1_VDD1), .VDD2(U1_VDD2), .GND(GND));
    (* id = "c1" *) CAP C1 (.A(C1_A), .B(GND));
    (* id = "c2" *) CAP C2 (.A(C2_A), .B(GND));
endmodule
"#;
        let sf = kinema_syntax::parser::parse("test.v", code).unwrap();
        let ir = kinema_elab::elaborate_sources(&[sf]).unwrap();
        let u1_uuid = &ir.components.iter().find(|c| c.refdes == "U1").unwrap().uuid;
        let c1_uuid = &ir.components.iter().find(|c| c.refdes == "C1").unwrap().uuid;
        let c2_uuid = &ir.components.iter().find(|c| c.refdes == "C2").unwrap().uuid;

        // U1 rotated 90 deg CCW at (100, 100):
        // local pad 1 at (2, 0) -> global (100, 98)
        // local pad 2 at (-2, 0) -> global (100, 102)
        // C1 on B.Cu (opposite side!) directly under pad 1 at (100, 98.5) -> planar dist ~ 0.5mm (PASS)
        // C2 on F.Cu far from pad 2 at (108, 102) with local pad 1 at (0, 0) -> planar dist = 8.0mm (FAIL)
        let pcb = format!(
            r#"(kicad_pcb (version 20241229) (generator "test")
  (net 0 "")
  (net 1 "V3_3")
  (net 2 "GND")
  (footprint "IC:QFN" (layer "F.Cu")
    (tstamp "{u1_uuid}")
    (at 100 100 90)
    (property "Reference" "U1")
    (property "Value" "IC")
    (pad "1" smd rect (at 2 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "V3_3"))
    (pad "2" smd rect (at -2 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "V3_3"))
    (pad "3" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu") (net 2 "GND"))
  )
  (footprint "C:0603" (layer "B.Cu")
    (tstamp "{c1_uuid}")
    (at 100 98.5)
    (property "Reference" "C1")
    (property "Value" "CAP")
    (pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "B.Cu") (net 1 "V3_3"))
    (pad "2" smd rect (at 1.5 0) (size 0.5 0.5) (layers "B.Cu") (net 2 "GND"))
  )
  (footprint "C:0603" (layer "F.Cu")
    (tstamp "{c2_uuid}")
    (at 108 102)
    (property "Reference" "C2")
    (property "Value" "CAP")
    (pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "V3_3"))
    (pad "2" smd rect (at 1.5 0) (size 0.5 0.5) (layers "F.Cu") (net 2 "GND"))
  )
)"#
        );
        let board = parse_kicad_pcb(&pcb).unwrap();
        let report = check_equivalence(&ir, &board);
        assert!(!report.ok);
        let dist_diags: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|d| d.code == codes::NEARBY_DISTANCE)
            .collect();
        assert_eq!(dist_diags.len(), 1, "Only C2 should fail distance: {:?}", dist_diags);
        let d = dist_diags[0];
        assert!(d.message.contains("U1.2") && d.message.contains("C2.1") && d.message.contains("8.00mm"));
        let actual = d.actual.as_ref().unwrap();
        assert_eq!(actual["distance_mm"], 8.0);
        assert_eq!(actual["same_side"], true);
        assert_eq!(actual["from"]["ref"], "U1");
        assert_eq!(actual["from"]["pad"], "2");
        assert_eq!(actual["to"]["ref"], "C2");
        assert_eq!(actual["to"]["pad"], "1");

        // Move C2 to opposite side at (100, 102.5) -> planar dist 0.5mm -> passes; and test opposite-side failure message
        let pcb_opp_fail = pcb
            .replace("(at 100 98.5)", "(at 105 98)")
            .replace("(at 108 102)", "(at 100.5 102)");
        let board2 = parse_kicad_pcb(&pcb_opp_fail).unwrap();
        let rep2 = check_equivalence(&ir, &board2);
        let opp_diag = rep2
            .diagnostics
            .iter()
            .find(|d| d.code == codes::NEARBY_DISTANCE)
            .expect("opposite-side C1 at 5mm should fail");
        assert_eq!(opp_diag.actual.as_ref().unwrap()["same_side"], false);
        assert!(opp_diag.message.contains("opposite sides"));
        assert!(opp_diag.message.contains("U1.1") && opp_diag.message.contains("C1.1"));
    }

    #[test]
    fn test_nearby_unbounded_mil_rotated_cap_th_and_multi_cap_hub() {
        let code = r#"
(* prefix = "U", footprint = "IC:DIP" *)
module IC (
    (* pad = "1", etype = "power_in", decouple = "required" *) inout VDD1,
    (* pad = "2", etype = "power_in", decouple = "required" *) inout VDD2,
    (* pad = "3", etype = "power_in", decouple = "required" *) inout VDD3,
    (* pad = "4", etype = "power_in" *) inout GND
);
endmodule
(* prefix = "C", footprint = "C:0603" *)
module CAP (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule
module top ();
    wire V3_3;
    wire GND;
    (* nearby *)
    wire v_unbounded;
    wire U1_VDD1;
    wire C1_A;
    (* nearby = "100mil" *)
    wire v_mil;
    wire U1_VDD2;
    wire C2_A;
    (* nearby = "3mm" *)
    wire v_multi;
    wire U1_VDD3;
    wire C3_A;
    wire C4_A;
    join j_v_unbounded (.P(V3_3), .C(v_unbounded));
    join j_U1_VDD1 (.P(v_unbounded), .C(U1_VDD1));
    join j_C1_A (.P(v_unbounded), .C(C1_A));
    join j_v_mil (.P(V3_3), .C(v_mil));
    join j_U1_VDD2 (.P(v_mil), .C(U1_VDD2));
    join j_C2_A (.P(v_mil), .C(C2_A));
    join j_v_multi (.P(V3_3), .C(v_multi));
    join j_U1_VDD3 (.P(v_multi), .C(U1_VDD3));
    join j_C3_A (.P(v_multi), .C(C3_A));
    join j_C4_A (.P(v_multi), .C(C4_A));
    (* id = "u1" *) IC U1 (.VDD1(U1_VDD1), .VDD2(U1_VDD2), .VDD3(U1_VDD3), .GND(GND));
    (* id = "c1" *) CAP C1 (.A(C1_A), .B(GND));
    (* id = "c2" *) CAP C2 (.A(C2_A), .B(GND));
    (* id = "c3" *) CAP C3 (.A(C3_A), .B(GND));
    (* id = "c4" *) CAP C4 (.A(C4_A), .B(GND));
endmodule
"#;
        let sf = kinema_syntax::parser::parse("test.v", code).unwrap();
        let ir = kinema_elab::elaborate_sources(&[sf]).unwrap();
        let uid = |r: &str| -> String {
            ir.components.iter().find(|c| c.refdes == r).unwrap().uuid.clone()
        };
        let (u1, c1, c2, c3, c4) = (uid("U1"), uid("C1"), uid("C2"), uid("C3"), uid("C4"));

        // - C1 on unbounded hub placed 50mm away -> must PASS!
        // - U1.2 is through-hole (*.Cu) at (10, 10); C2 is on B.Cu at (12, 10) rotated 180 deg
        //   with local pad 1 at (-1, 0) -> global pad 1 at (13, 10) -> dist = 3.0mm > 100mil (2.54mm) -> FAIL with same_side=true!
        // - U1.3 at (20, 10); C3 at (18, 10) (2mm left) & C4 at (22, 10) (2mm right):
        //   both <= 3mm from U1.3 despite C3-C4 = 4mm > 3mm -> PASS!
        let pcb = format!(
            r#"(kicad_pcb (version 20241229) (generator "test")
  (net 0 "") (net 1 "V3_3") (net 2 "GND")
  (footprint "IC:DIP" (layer "F.Cu") (tstamp "{u1}") (at 10 10)
    (property "Reference" "U1") (property "Value" "IC")
    (pad "1" thru_hole circle (at -5 0) (size 1 1) (layers "*.Cu") (net 1 "V3_3"))
    (pad "2" thru_hole circle (at 0 0) (size 1 1) (layers "*.Cu") (net 1 "V3_3"))
    (pad "3" smd rect (at 10 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "V3_3"))
    (pad "4" thru_hole circle (at 0 5) (size 1 1) (layers "*.Cu") (net 2 "GND"))
  )
  (footprint "C:0603" (layer "F.Cu") (tstamp "{c1}") (at 60 60)
    (property "Reference" "C1") (property "Value" "CAP")
    (pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "V3_3"))
    (pad "2" smd rect (at 1 0) (size 0.5 0.5) (layers "F.Cu") (net 2 "GND"))
  )
  (footprint "C:0603" (layer "B.Cu") (tstamp "{c2}") (at 12 10 180)
    (property "Reference" "C2") (property "Value" "CAP")
    (pad "1" smd rect (at -1 0) (size 0.5 0.5) (layers "B.Cu") (net 1 "V3_3"))
    (pad "2" smd rect (at 1 0) (size 0.5 0.5) (layers "B.Cu") (net 2 "GND"))
  )
  (footprint "C:0603" (layer "F.Cu") (tstamp "{c3}") (at 18 10)
    (property "Reference" "C3") (property "Value" "CAP")
    (pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "V3_3"))
    (pad "2" smd rect (at -1 0) (size 0.5 0.5) (layers "F.Cu") (net 2 "GND"))
  )
  (footprint "C:0603" (layer "F.Cu") (tstamp "{c4}") (at 22 10)
    (property "Reference" "C4") (property "Value" "CAP")
    (pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "V3_3"))
    (pad "2" smd rect (at 1 0) (size 0.5 0.5) (layers "F.Cu") (net 2 "GND"))
  )
)"#
        );
        let board = parse_kicad_pcb(&pcb).unwrap();
        let rep = check_equivalence(&ir, &board);
        let dist_diags: Vec<_> = rep
            .diagnostics
            .iter()
            .filter(|d| d.code == codes::NEARBY_DISTANCE)
            .collect();
        assert_eq!(dist_diags.len(), 1, "Only rotated C2 (>100mil) must fail: {:?}", dist_diags);
        let d = dist_diags[0];
        assert_eq!(d.actual.as_ref().unwrap()["distance_mm"], 3.0);
        assert_eq!(d.actual.as_ref().unwrap()["same_side"], true, "thru_hole *.Cu + B.Cu shares copper side");
        assert_eq!(d.expected.as_ref().unwrap()["limit"], "100mil");
    }

    #[test]
    fn test_length_branches_arcs_min_and_diffpair_width_skew_uncoupled_asymmetric() {
        let code = r#"
(* prefix = "U", footprint = "IC:QFN" *)
module IC (
    (* pad = "1", etype = "bidirectional" *) inout DP,
    (* pad = "2", etype = "bidirectional" *) inout DN
);
endmodule
module top ();
    (* diffpair = "USB_D" *)
    wire USB_D_P;
    (* diffpair = "USB_D" *)
    wire USB_D_N;
    (* id = "u1" *) IC U1 (.DP(USB_D_P), .DN(USB_D_N));
    (* id = "u2" *) IC U2 (.DP(USB_D_P), .DN(USB_D_N));
endmodule
"#;
        let sf = kinema_syntax::parser::parse("test.v", code).unwrap();
        let ir = kinema_elab::elaborate_sources(&[sf]).unwrap();
        let u1 = &ir.components.iter().find(|c| c.refdes == "U1").unwrap().uuid;
        let u2 = &ir.components.iter().find(|c| c.refdes == "U2").unwrap().uuid;

        let mut rules = kinema_syntax::project::RulesSection::default();
        rules.length.insert(
            "usb_len".into(),
            kinema_syntax::project::LengthRuleConfig {
                nets: vec!["USB_D_P".into(), "USB_D_N".into()],
                min: Some("10mm".into()),
                max: Some("20mm".into()),
                ..Default::default()
            },
        );
        rules.diffpair.insert(
            "usb_geom".into(),
            kinema_syntax::project::DiffPairRuleConfig {
                pair: Some("USB_D".into()),
                min_width: Some("0.20mm".into()),
                max_width: Some("0.30mm".into()),
                min_gap: Some("0.12mm".into()),
                max_gap: Some("0.20mm".into()),
                max_skew: Some("1.0mm".into()),
                pad_escape: Some("0mm".into()),
                max_uncoupled: Some("1.0mm".into()),
                ..Default::default()
            },
        );

        // 1. Test branched length (exceeds 20mm), arc width below min_width, max_width exceeded,
        //    intra-pair skew exceeded, AND asymmetric uncoupled detour on N (> 1.0mm)
        let pcb_violations = format!(
            r#"(kicad_pcb (version 20241229) (generator "test")
  (general (thickness 1.6))
  (net 0 "") (net 1 "USB_D_P") (net 2 "USB_D_N")
  (footprint "IC:QFN" (layer "F.Cu") (tstamp "{u1}") (at 0 0)
    (property "Reference" "U1") (property "Value" "IC")
    (pad "1" smd rect (at 0 0) (size 0.3 0.3) (net 1 "USB_D_P"))
    (pad "2" smd rect (at 0 0.4) (size 0.3 0.3) (net 2 "USB_D_N"))
  )
  (footprint "IC:QFN" (layer "F.Cu") (tstamp "{u2}") (at 12 0)
    (property "Reference" "U2") (property "Value" "IC")
    (pad "1" smd rect (at 0 0) (size 0.3 0.3) (net 1 "USB_D_P"))
    (pad "2" smd rect (at 0 0.4) (size 0.3 0.3) (net 2 "USB_D_N"))
  )
  (segment (start 0 0) (end 8 0) (width 0.35) (layer "F.Cu") (net 1))
  (arc (start 8 0) (mid 9 0) (end 10 0) (width 0.15) (layer "F.Cu") (net 1))
  (segment (start 0 0.4) (end 12 0.4) (width 0.25) (layer "F.Cu") (net 2))
  (segment (start 6 0.4) (end 6 10.4) (width 0.25) (layer "F.Cu") (net 2))
)"#
        );
        // Net 1 (P): 8 + 2 = 10.0mm (OK for length, violates max_width=0.35 and arc min_width=0.15)
        // Net 2 (N): 12 + 10 (T-branch!) = 22.0mm (> 20mm length, skew=12mm > 1mm, uncoupled branch on N = 10mm > 1mm!)
        let b1 = parse_kicad_pcb_with_geometry(&pcb_violations).unwrap();
        let r1 = check_equivalence_with_rules(&ir, &b1, Some(&rules));
        assert!(!r1.ok);
        assert!(r1.diagnostics.iter().any(|d| d.code == codes::LENGTH_EXCEEDED && d.subject.name.as_deref() == Some("USB_D_N")));
        assert!(r1.diagnostics.iter().any(|d| d.code == codes::DIFFPAIR_MISMATCH && d.expected.as_ref().unwrap()["constraint"] == "min_width"));
        assert!(r1.diagnostics.iter().any(|d| d.code == codes::DIFFPAIR_MISMATCH && d.expected.as_ref().unwrap()["constraint"] == "max_width"));
        assert!(r1.diagnostics.iter().any(|d| d.code == codes::DIFFPAIR_MISMATCH && d.expected.as_ref().unwrap()["constraint"] == "max_gap"));
        assert!(r1.diagnostics.iter().any(|d| d.code == codes::DIFFPAIR_MISMATCH && d.expected.as_ref().unwrap()["constraint"] == "max_skew"));

        // 2. Test min length violation (< 10mm) + opposite copper layers (F.Cu vs B.Cu -> uncoupled) + full board polarity swap
        let pcb_min_and_swap = format!(
            r#"(kicad_pcb (version 20241229) (generator "test")
  (general (thickness 1.6))
  (net 0 "") (net 1 "USB_D_P") (net 2 "USB_D_N")
  (footprint "IC:QFN" (layer "F.Cu") (tstamp "{u1}") (at 0 0)
    (property "Reference" "U1") (property "Value" "IC")
    (pad "1" smd rect (at 0 0) (size 0.3 0.3) (net 2 "USB_D_N"))
    (pad "2" smd rect (at 0 0.4) (size 0.3 0.3) (net 1 "USB_D_P"))
  )
  (footprint "IC:QFN" (layer "F.Cu") (tstamp "{u2}") (at 6 0)
    (property "Reference" "U2") (property "Value" "IC")
    (pad "1" smd rect (at 0 0) (size 0.3 0.3) (net 2 "USB_D_N"))
    (pad "2" smd rect (at 0 0.4) (size 0.3 0.3) (net 1 "USB_D_P"))
  )
  (segment (start 0 0) (end 6 0) (width 0.25) (layer "F.Cu") (net 1))
  (segment (start 0 0.4) (end 6 0.4) (width 0.25) (layer "B.Cu") (net 2))
)"#
        );
        let b2 = parse_kicad_pcb_with_geometry(&pcb_min_and_swap).unwrap();
        let r2 = check_equivalence_with_rules(&ir, &b2, Some(&rules));
        assert!(r2.diagnostics.iter().any(|d| d.code == codes::LENGTH_EXCEEDED && d.message.contains("below min")));
        assert!(r2.diagnostics.iter().any(|d| d.code == codes::DIFFPAIR_MISMATCH && d.actual.as_ref().unwrap()["constraint"] == "polarity"));
        assert!(r2.diagnostics.iter().any(|d| d.code == codes::DIFFPAIR_MISMATCH && d.message.contains("no same-layer partner")));

        // 3. Test max_uncoupled allowance: diagonal transition length hypot(0.5, 0.6) = 0.781mm
        //    passes when max_uncoupled=1.0mm, and fails when tightened to max_uncoupled=0.5mm.
        let pcb_uncoupled_ok = format!(
            r#"(kicad_pcb (version 20241229) (generator "test")
  (general (thickness 1.6))
  (net 0 "") (net 1 "USB_D_P") (net 2 "USB_D_N")
  (footprint "IC:QFN" (layer "F.Cu") (tstamp "{u1}") (at 0 0)
    (property "Reference" "U1") (property "Value" "IC")
    (pad "1" smd rect (at 0 0) (size 0.3 0.3) (net 1 "USB_D_P"))
    (pad "2" smd rect (at 0 0.4) (size 0.3 0.3) (net 2 "USB_D_N"))
  )
  (footprint "IC:QFN" (layer "F.Cu") (tstamp "{u2}") (at 12 0)
    (property "Reference" "U2") (property "Value" "IC")
    (pad "1" smd rect (at 0 0) (size 0.3 0.3) (net 1 "USB_D_P"))
    (pad "2" smd rect (at 0 0.4) (size 0.3 0.3) (net 2 "USB_D_N"))
  )
  (segment (start 0 0) (end 0.5 0) (width 0.25) (layer "F.Cu") (net 1))
  (segment (start 0.5 0) (end 12 0) (width 0.25) (layer "F.Cu") (net 1))
  (segment (start 0 1.0) (end 0.5 0.4) (width 0.25) (layer "F.Cu") (net 2))
  (segment (start 0.5 0.4) (end 12 0.4) (width 0.25) (layer "F.Cu") (net 2))
)"#
        );
        let b3 = parse_kicad_pcb_with_geometry(&pcb_uncoupled_ok).unwrap();
        let r3 = check_equivalence_with_rules(&ir, &b3, Some(&rules));
        assert!(r3.ok, "0.781mm uncoupled transition within max_uncoupled=1.0mm should pass: {:?}", r3.diagnostics);

        let mut tighter_rules = rules.clone();
        tighter_rules.diffpair.get_mut("usb_geom").unwrap().max_uncoupled = Some("0.5mm".into());
        let r4 = check_equivalence_with_rules(&ir, &b3, Some(&tighter_rules));
        assert!(
            r4.diagnostics.iter().any(|d| d.code == codes::DIFFPAIR_MISMATCH && d.expected.as_ref().unwrap()["constraint"] == "max_gap"),
            "0.781mm uncoupled transition must fail when max_uncoupled=0.5mm: {:?}",
            r4.diagnostics
        );
    }
}
