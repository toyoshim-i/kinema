pub mod codes;
pub mod diagnostic;
pub mod rules;

pub use diagnostic::{Diagnostic, LintReport, Related, Subject};
pub use rules::{check_rules, check_rules_with_resolver, infer_port_polarity};

use kinema_syntax::ast::SourceFile;
use kinema_syntax::parser::parse;

pub fn lint_source_files(files: &[SourceFile]) -> LintReport {
    let diags = check_rules(files);
    LintReport::from_diagnostics(diags)
}

pub fn lint_source_files_with_resolver(
    files: &[SourceFile],
    fp_resolver: &kinema_kicad::FootprintResolver,
) -> LintReport {
    let diags = check_rules_with_resolver(files, fp_resolver);
    LintReport::from_diagnostics(diags)
}

pub fn lint_str(filename: &str, content: &str) -> Result<LintReport, kinema_syntax::SyntaxError> {
    let ast = parse(filename, content)?;
    Ok(lint_source_files(&[ast]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_rule_triggered(code: &str, expected_rule: &str) {
        let report = lint_str("test.v", code).expect("must parse");
        let found = report.diagnostics.iter().any(|d| d.code == expected_rule);
        assert!(
            found,
            "Expected rule '{}' to trigger, but got diagnostics: {:?}",
            expected_rule,
            report.diagnostics
        );

        // Verify JSON serialization conforms to spec
        let json_str = serde_json::to_string(&report).expect("must serialize");
        assert!(json_str.contains(expected_rule));
    }

    #[test]
    fn test_rule_undeclared_net() {
        let code = r#"
module leaf (inout A); endmodule
module top ();
    leaf u1 (.A(undeclared_net));
endmodule
"#;
        check_rule_triggered(code, "undeclared-net");
    }

    #[test]
    fn test_rule_width_mismatch() {
        let code = r#"
module leaf (inout [7:0] bus); endmodule
module top ();
    wire wire1;
    leaf u1 (.bus(wire1));
endmodule
"#;
        check_rule_triggered(code, "width-mismatch");
    }

    #[test]
    fn test_rule_missing_port() {
        let code = r#"
module leaf (inout A, inout B); endmodule
module top ();
    wire w;
    leaf u1 (.A(w));
endmodule
"#;
        check_rule_triggered(code, "missing-port");
    }

    #[test]
    fn test_rule_unknown_attr() {
        let code = r#"
(* bogus_attribute = "bad" *)
module leaf (inout A); endmodule
module top ();
    leaf u1 (.A());
endmodule
"#;
        check_rule_triggered(code, "unknown-attr");
    }

    #[test]
    fn test_rule_property_attr_valid() {
        let code = r#"
(* footprint = "Resistor_SMD:R_0603_1608Metric", prefix = "R", property = "LCSC PN=C546649" *)
module leaf (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
); endmodule
module top ();
    wire w;
    (* property = "Vendor=Custom" *)
    leaf u1 (.A(w), .B(w));
endmodule
"#;
        let report = lint_str("test.v", code).unwrap();
        assert!(report.ok, "Valid property attributes should pass lint: {:?}", report.diagnostics);
    }

    #[test]
    fn test_rule_property_attr_invalid_format() {
        let code = r#"
(* footprint = "Package:DIP-8", prefix = "U", property = "NoSeparator" *)
module leaf ((* pad = "1", etype = "passive" *) inout A); endmodule
module top ();
    leaf u1 (.A());
endmodule
"#;
        check_rule_triggered(code, "unknown-attr");
    }

    #[test]
    fn test_rule_unknown_param() {
        let code = r#"
module leaf (inout A); endmodule
module top ();
    leaf #(.bad_param("1")) u1 (.A());
endmodule
"#;
        check_rule_triggered(code, "unknown-param");
    }

    #[test]
    fn test_rule_param_missing() {
        let code = r#"
module leaf #(parameter value = "") (inout A); endmodule
module top ();
    leaf u1 (.A());
endmodule
"#;
        check_rule_triggered(code, "param-missing");
    }

    #[test]
    fn test_rule_unit_invalid() {
        let code = r#"
module top ();
    (* width = "5" *)
    wire bad_width;
endmodule
"#;
        check_rule_triggered(code, "unit-invalid");
    }

    #[test]
    fn test_rule_duplicate_module() {
        let code = r#"
module dupe (); endmodule
module dupe (); endmodule
"#;
        check_rule_triggered(code, "duplicate-module");
    }

    #[test]
    fn test_rule_top_module() {
        let code = r#"
module top1 (); endmodule
module top2 (); endmodule
"#;
        check_rule_triggered(code, "top-module");
    }

    #[test]
    fn test_rule_recursive_instance() {
        let code = r#"
module rec ();
    rec u1 ();
endmodule
"#;
        check_rule_triggered(code, "recursive-instance");
    }

    #[test]
    fn test_rule_leaf_incomplete() {
        let code = r#"
module leaf (inout A); endmodule
module top ();
    leaf u1 (.A());
endmodule
"#;
        check_rule_triggered(code, "leaf-incomplete");
    }

    #[test]
    fn test_rule_pad_duplicate() {
        let code = r#"
(* prefix = "U" *)
module leaf (
    (* pad = "1", etype = "input" *) inout A,
    (* pad = "1", etype = "output" *) inout B
);
endmodule
module top ();
    leaf u1 (.A(), .B());
endmodule
"#;
        check_rule_triggered(code, "pad-duplicate");
    }

    #[test]
    fn test_rule_pad_count() {
        let code = r#"
(* prefix = "U", footprint = "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm" *)
module leaf (
    (* pad = "1", etype = "input" *) inout A
);
endmodule
module top ();
    leaf u1 (.A());
endmodule
"#;
        check_rule_triggered(code, "pad-count");
    }

    #[test]
    fn test_rule_footprint_missing() {
        let code = r#"
(* prefix = "R" *)
module R (
    (* pad = "1", etype = "passive" *) inout A
);
endmodule
module top ();
    R r1 (.A());
endmodule
"#;
        check_rule_triggered(code, "footprint-missing");
    }

    #[test]
    fn test_rule_hub_direct_pad() {
        let code = r#"
module leaf (inout A); endmodule
module top ();
    (* nearby *)
    wire hub1;
    leaf u1 (.A(hub1));
endmodule
"#;
        check_rule_triggered(code, "hub-direct-pad");
    }

    #[test]
    fn test_rule_hub_too_few() {
        let code = r#"
module join (inout P, inout C); endmodule
module leaf (inout A); endmodule
module top ();
    (* nearby *)
    wire hub1;
    wire u1_A;
    join j_u1_A (.P(hub1), .C(u1_A));
    leaf u1 (.A(u1_A));
endmodule
"#;
        check_rule_triggered(code, "hub-too-few");
    }

    #[test]
    fn test_rule_join_cycle() {
        let code = r#"
module join (inout P, inout C); endmodule
module top ();
    wire w1;
    wire w2;
    join j_w1 (.P(w2), .C(w1));
    join j_w2 (.P(w1), .C(w2));
endmodule
"#;
        check_rule_triggered(code, "join-cycle");
    }

    #[test]
    fn test_rule_join_name() {
        let code = r#"
module join (inout P, inout C); endmodule
module top ();
    wire w1;
    wire w2;
    join wrong_name (.P(w1), .C(w2));
endmodule
"#;
        check_rule_triggered(code, "join-name");
    }

    #[test]
    fn test_rule_pin_wire_name() {
        let code = r#"
module join (inout P, inout C); endmodule
module leaf (inout A); endmodule
module top ();
    (* nearby *)
    wire hub1;
    wire wrong_wire_name;
    join j_wrong_wire_name (.P(hub1), .C(wrong_wire_name));
    leaf u1 (.A(wrong_wire_name));
endmodule
"#;
        check_rule_triggered(code, "pin-wire-name");
    }

    #[test]
    fn test_rule_pin_wire_shape() {
        let code = r#"
module join (inout P, inout C); endmodule
module leaf (inout A, inout B); endmodule
module top ();
    (* nearby *)
    wire hub1;
    wire u1_A;
    join j_u1_A (.P(hub1), .C(u1_A));
    leaf u1 (.A(u1_A), .B(u1_A));
endmodule
"#;
        check_rule_triggered(code, "pin-wire-shape");
    }

    #[test]
    fn test_rule_pin_wire_attr() {
        let code = r#"
module join (inout P, inout C); endmodule
module leaf (inout A); endmodule
module top ();
    (* nearby *)
    wire hub1;
    (* width = "0.5mm" *)
    wire u1_A;
    join j_u1_A (.P(hub1), .C(u1_A));
    leaf u1 (.A(u1_A));
endmodule
"#;
        check_rule_triggered(code, "pin-wire-attr");
    }

    #[test]
    fn test_rule_decouple_missing() {
        let code = r#"
(* prefix = "U", footprint = "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm" *)
module leaf (
    (* pad = "8", etype = "power_in", decouple = "required" *) inout VCC
);
endmodule
module top ();
    wire VCC;
    leaf u1 (.VCC(VCC));
endmodule
"#;
        check_rule_triggered(code, "decouple-missing");
    }

    #[test]
    fn test_rule_decouple_multi_pad() {
        let code = r#"
(* prefix = "U" *)
module leaf (
    (* pad = "1,8", etype = "power_in", decouple = "required" *) inout VCC
);
endmodule
module top ();
    leaf u1 (.VCC());
endmodule
"#;
        check_rule_triggered(code, "decouple-multi-pad");
    }

    #[test]
    fn test_rule_power_unconnected() {
        let code = r#"
(* prefix = "U" *)
module leaf (
    (* pad = "1", etype = "power_in" *) inout VCC
);
endmodule
module top ();
    leaf u1 (.VCC());
endmodule
"#;
        check_rule_triggered(code, "power-unconnected");
    }

    #[test]
    fn test_rule_power_conflict() {
        let code = r#"
(* prefix = "U" *)
module leaf (
    (* pad = "1", etype = "power_out" *) inout OUT1
);
endmodule
module top ();
    wire net1;
    leaf u1 (.OUT1(net1));
    leaf u2 (.OUT1(net1));
endmodule
"#;
        check_rule_triggered(code, "power-conflict");
    }

    #[test]
    fn test_rule_nc_connected() {
        let code = r#"
(* prefix = "U" *)
module leaf (
    (* pad = "1", etype = "no_connect" *) inout NC
);
endmodule
module top ();
    wire net1;
    leaf u1 (.NC(net1));
endmodule
"#;
        check_rule_triggered(code, "nc-connected");
    }

    #[test]
    fn test_rule_diffpair_invalid() {
        let code = r#"
module top ();
    (* diffpair = "USB_D" *)
    wire USB_DP;
    (* diffpair = "USB_D" *)
    wire USB_WRONG;
endmodule
"#;
        check_rule_triggered(code, "diffpair-invalid");
    }

    #[test]
    fn test_rule_duplicate_identity() {
        let code = r#"
module leaf (inout A); endmodule
module top ();
    (* id = "same_id" *)
    leaf u1 (.A());
    (* id = "same_id" *)
    leaf u2 (.A());
endmodule
"#;
        check_rule_triggered(code, "duplicate-identity");
    }

    #[test]
    fn test_rule_constraint_conflict() {
        let code = r#"
module top ();
    (* width = "0.5mm" *)
    wire net1;
    (* width = "1.0mm" *)
    wire net1;
endmodule
"#;
        check_rule_triggered(code, "constraint-conflict");
    }

    #[test]
    fn test_rule_constraint_conflict_across_join() {
        let code = r#"
module top ();
    (* width = "0.5mm" *)
    wire parent_wire;
    (* width = "1.0mm" *)
    wire child_wire;
    join j_child (.P(parent_wire), .C(child_wire));
endmodule
"#;
        check_rule_triggered(code, "constraint-conflict");
    }

    #[test]
    fn test_rule_single_pin_net() {
        let code = r#"
(* prefix = "U" *)
module leaf (
    (* pad = "1", etype = "output" *) inout A
);
endmodule
module top ();
    wire lone_wire;
    leaf u1 (.A(lone_wire));
endmodule
"#;
        check_rule_triggered(code, "single-pin-net");
    }

    #[test]
    fn test_rule_undriven_net() {
        let code = r#"
(* prefix = "U" *)
module leaf (
    (* pad = "1", etype = "input" *) inout IN1,
    (* pad = "2", etype = "input" *) inout IN2
);
endmodule
module top ();
    wire float_wire;
    leaf u1 (.IN1(float_wire), .IN2(float_wire));
endmodule
"#;
        check_rule_triggered(code, "undriven-net");
    }

    #[test]
    fn test_lint_timer_core_clean() {
        let path = std::path::Path::new("../../examples/timer_core.v");
        let std_path = std::path::Path::new("../../lib/std.v");
        if path.exists() && std_path.exists() {
            let tc_content = std::fs::read_to_string(path).expect("read timer_core.v");
            let std_content = std::fs::read_to_string(std_path).expect("read std.v");

            let tc_ast = parse("timer_core.v", &tc_content).expect("parse timer_core.v");
            let std_ast = parse("std.v", &std_content).expect("parse std.v");

            let report = lint_source_files(&[std_ast, tc_ast]);
            let errors: Vec<_> = report.diagnostics.iter().filter(|d| d.severity == "error").collect();
            assert!(
                errors.is_empty(),
                "timer_core.v must have 0 lint errors, but found: {:?}",
                errors
            );
        }
    }

    #[test]
    fn test_lint_join_order_independence() {
        let code = r#"
module join (inout P, inout C); endmodule
(* prefix = "U", footprint = "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm" *)
module leaf (
    (* pad = "1", etype = "power_in" *) inout GND,
    (* pad = "2", etype = "input" *) inout IN,
    (* pad = "3", etype = "output" *) inout OUT,
    (* pad = "4", etype = "input" *) inout EN,
    (* pad = "5", etype = "input" *) inout NC1,
    (* pad = "6", etype = "input" *) inout NC2,
    (* pad = "7", etype = "input" *) inout NC3,
    (* pad = "8", etype = "power_in", decouple = "required" *) inout VCC
);
endmodule
(* prefix = "C", footprint = "Capacitor_SMD:C_0603_1608Metric" *)
module C #(parameter value = "") (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule

module top (
    (* etype = "power_in" *) inout VCC,
    (* etype = "power_in" *) inout GND,
    (* etype = "input" *) inout SIG_IN,
    (* etype = "output" *) inout SIG_OUT
);
    (* nearby *) wire vcc_u1;
    wire u1_VCC;
    wire c1_A;

    // Component instances BEFORE joins!
    leaf u1 (
        .GND(GND),
        .IN(SIG_IN),
        .OUT(SIG_OUT),
        .EN(VCC),
        .NC1(),
        .NC2(),
        .NC3(),
        .VCC(u1_VCC)
    );
    C #(.value("100n")) c1 (
        .A(c1_A),
        .B(GND)
    );

    // joins AFTER component instances!
    join j_vcc_u1 (.P(VCC), .C(vcc_u1));
    join j_u1_VCC (.P(vcc_u1), .C(u1_VCC));
    join j_c1_A (.P(vcc_u1), .C(c1_A));
endmodule
"#;
        let report = lint_str("test_order.v", code).expect("must parse");
        let errors: Vec<_> = report.diagnostics.iter().filter(|d| d.severity == "error").collect();
        assert!(
            errors.is_empty(),
            "Expected 0 errors when joins are placed after component instances, but got: {:?}",
            errors
        );
    }

    #[test]
    fn test_hub_direct_pad_suppresses_pin_wire_diagnostics() {
        let code = r#"
module join (inout P, inout C); endmodule
module leaf (inout A); endmodule
module top ();
    wire VCC;
    (* nearby *)
    wire hub1;
    join j_hub1 (.P(VCC), .C(hub1));
    leaf u1 (.A(hub1));
endmodule
"#;
        let report = lint_str("test.v", code).expect("must parse");
        assert!(report.diagnostics.iter().any(|d| d.code == "hub-direct-pad"));
        assert!(!report.diagnostics.iter().any(|d| d.code == "pin-wire-name"), "Must not cascade pin-wire-name: {:?}", report.diagnostics);
        assert!(!report.diagnostics.iter().any(|d| d.code == "pin-wire-attr"), "Must not cascade pin-wire-attr: {:?}", report.diagnostics);
    }

    #[test]
    fn test_rule_invalid_etype_typo() {
        let code = r#"
module leaf (
    (* pad = "1", etype = "outptu" *) inout A
);
endmodule
"#;
        let report = lint_str("test.v", code).expect("must parse");
        assert!(!report.ok);
        assert!(report.diagnostics.iter().any(|d| d.code == "unknown-attr" && d.message.contains("outptu")), "Expected unknown-attr for etype typo: {:?}", report.diagnostics);
    }

    #[test]
    fn test_rule_pad_count_sot23_5() {
        let code = r#"
(* prefix = "U", footprint = "Package_TO_SOT_SMD:SOT-23-5" *)
module leaf (
    (* pad = "1", etype = "passive" *) inout P1,
    (* pad = "2", etype = "passive" *) inout P2,
    (* pad = "3", etype = "passive" *) inout P3
);
endmodule
module top ();
    leaf u1 (.P1(), .P2(), .P3());
endmodule
"#;
        let report = lint_str("test.v", code).expect("must parse");
        assert!(!report.ok);
        // SOT-23-5 has 5 pads, but only 3 provided -> pad-count error
        assert!(report.diagnostics.iter().any(|d| d.code == "pad-count"), "SOT-23-5 must require 5 pads, got: {:?}", report.diagnostics);
    }

    #[test]
    fn test_rule_footprint_nonexistent_fails() {
        // Mock a directory with fp-lib-table where Nope is not found
        let temp_dir = std::env::temp_dir().join(format!("kinema_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);
        let table_path = temp_dir.join("fp-lib-table");
        let _ = std::fs::write(&table_path, "(fp_lib_table\n  (lib (name \"SomeLib\")(type \"KiCad\")(uri \"some\"))\n)");

        let code = r#"
(* prefix = "U", footprint = "Nope:DoesNotExist" *)
module leaf (
    (* pad = "1", etype = "passive" *) inout A
);
endmodule
module top ();
    leaf u1 (.A());
endmodule
"#;
        let file_path = temp_dir.join("test.v");
        let _ = std::fs::write(&file_path, code);
        let ast = kinema_syntax::parser::parse(&file_path.display().to_string(), code).expect("must parse");
        let report = lint_source_files(&[ast]);
        let _ = std::fs::remove_dir_all(&temp_dir);

        assert!(!report.ok);
        assert!(report.diagnostics.iter().any(|d| d.code == "footprint-missing"), "Nope:DoesNotExist must report footprint-missing: {:?}", report.diagnostics);
    }

    #[test]
    fn test_rule_mutual_recursion() {
        let code = r#"
module A ();
    B inst_b ();
endmodule
module B ();
    A inst_a ();
endmodule
"#;
        let report = lint_str("test.v", code).expect("must parse");
        assert!(!report.ok);
        let rec_diags: Vec<_> = report.diagnostics.iter().filter(|d| d.code == "recursive-instance").collect();
        assert!(!rec_diags.is_empty(), "Expected recursive-instance diagnostic for mutual recursion: {:?}", report.diagnostics);
        assert!(rec_diags.iter().any(|d| d.message.contains("A -> B -> A") || d.message.contains("B -> A -> B")));
    }

    #[test]
    fn test_rule_power_conflict_across_join() {
        let code = r#"
module join (inout P, inout C); endmodule
(* prefix = "U" *)
module pwr_source (
    (* pad = "1", etype = "power_out" *) inout OUT
);
endmodule
module top ();
    wire vcc_main;
    wire w1;
    wire w2;
    pwr_source u1 (.OUT(w1));
    pwr_source u2 (.OUT(w2));
    join j_w1 (.P(vcc_main), .C(w1));
    join j_w2 (.P(vcc_main), .C(w2));
endmodule
"#;
        check_rule_triggered(code, "power-conflict");
    }

    #[test]
    fn test_rule_undriven_net_across_join() {
        let code = r#"
module join (inout P, inout C); endmodule
(* prefix = "U" *)
module receiver (
    (* pad = "1", etype = "input" *) inout IN
);
endmodule
module top ();
    wire bus_sig;
    wire w1;
    wire w2;
    receiver u1 (.IN(w1));
    receiver u2 (.IN(w2));
    join j_w1 (.P(bus_sig), .C(w1));
    join j_w2 (.P(bus_sig), .C(w2));
endmodule
"#;
        check_rule_triggered(code, "undriven-net");
    }

    #[test]
    fn test_rule_undriven_net_ignores_passive_nets() {
        let code = r#"
(* prefix = "R" *)
module res (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule
(* prefix = "C" *)
module cap (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule
(* prefix = "U" *)
module mcu (
    (* pad = "1", etype = "input" *) inout RUN,
    (* pad = "2", etype = "power_in" *) inout VCC,
    (* pad = "3", etype = "power_in" *) inout GND
);
endmodule
module top ();
    wire vcc;
    wire gnd;
    wire rc_node;
    wire run_n;
    res r1 (.A(vcc), .B(rc_node));
    cap c1 (.A(rc_node), .B(gnd));
    res r2 (.A(vcc), .B(run_n));
    mcu u1 (.RUN(run_n), .VCC(vcc), .GND(gnd));
endmodule
"#;
        let ast = parse("test.v", code).expect("parse should succeed");
        let report = lint_source_files(&[ast]);
        let undriven: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|d| d.code == "undriven-net")
            .collect();
        assert!(
            undriven.is_empty(),
            "Passive-only and input+passive nets must not trigger undriven-net, got: {:?}",
            undriven
        );
    }

    #[test]
    fn test_value_attribute_allowed_on_leaf_and_instance() {
        let code = r#"
(* prefix = "C", mpn = "CL21A106KAYNNNE", value = "10u" *)
module C0805_10U (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule
module top ();
    wire vcc;
    wire gnd;
    C0805_10U c1 (.A(vcc), .B(gnd));
    (* value = "10u 16V" *) C0805_10U c2 (.A(vcc), .B(gnd));
endmodule
"#;
        let ast = parse("test.v", code).expect("parse should succeed");
        let report = lint_source_files(&[ast]);
        let unknown: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|d| d.code == "unknown-attr")
            .collect();
        assert!(
            unknown.is_empty(),
            "value attribute must be valid on leaf modules and instances, got: {:?}",
            unknown
        );
    }

    #[test]
    fn test_nearby_distance_unit_validation() {
        let valid_code = r#"
(* prefix = "U", footprint = "SOIC-8" *)
module IC (
    (* pad = "1", etype = "power_in", decouple = "required" *) inout VCC,
    (* pad = "2", etype = "power_in" *) inout GND
);
endmodule
(* prefix = "C", footprint = "C_0603" *)
module CAP (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule
module top ();
    wire vcc;
    wire gnd;
    (* nearby = "3mm" *)
    wire vcc_u1;
    wire U1_VCC;
    wire C1_A;
    join j_vcc_u1 (.P(vcc), .C(vcc_u1));
    join j_U1_VCC (.P(vcc_u1), .C(U1_VCC));
    join j_C1_A (.P(vcc_u1), .C(C1_A));
    IC U1 (.VCC(U1_VCC), .GND(gnd));
    CAP C1 (.A(C1_A), .B(gnd));
endmodule
"#;
        let ast = parse("valid_nearby.v", valid_code).unwrap();
        let report = lint_source_files(&[ast]);
        assert!(
            !report.diagnostics.iter().any(|d| d.code == "unit-invalid" || d.code == "unknown-attr"),
            "valid (* nearby = \"3mm\" *) must pass lint: {:?}",
            report.diagnostics
        );

        let bad_unit = valid_code.replace("nearby = \"3mm\"", "nearby = \"3\"");
        let ast_bad = parse("bad_nearby.v", &bad_unit).unwrap();
        let report_bad = lint_source_files(&[ast_bad]);
        assert!(
            report_bad.diagnostics.iter().any(|d| d.code == "unit-invalid"),
            "unitless nearby distance must emit unit-invalid: {:?}",
            report_bad.diagnostics
        );

        let neg_unit = valid_code.replace("nearby = \"3mm\"", "nearby = \"-1mm\"");
        let ast_neg = parse("neg_nearby.v", &neg_unit).unwrap();
        let report_neg = lint_source_files(&[ast_neg]);
        assert!(
            report_neg.diagnostics.iter().any(|d| d.code == "unit-invalid"),
            "non-positive nearby distance must emit unit-invalid: {:?}",
            report_neg.diagnostics
        );
    }

    #[test]
    fn test_diffpair_polarity_reversed_on_ports_and_series_resistors() {
        let base_defs = r#"
(* prefix = "J", footprint = "USB_C" *)
module USB_CONN (
    (* pad = "1", etype = "bidirectional" *) inout DP,
    (* pad = "2", etype = "bidirectional" *) inout DN
);
endmodule
(* prefix = "U", footprint = "MCU_QFN" *)
module MCU_IC (
    (* pad = "1", etype = "bidirectional" *) inout USB_DP,
    (* pad = "2", etype = "bidirectional" *) inout USB_DN
);
endmodule
(* prefix = "R", footprint = "R_0402" *)
module RES (
    (* pad = "1", etype = "passive" *) inout A,
    (* pad = "2", etype = "passive" *) inout B
);
endmodule
"#;
        // 1. Passing USB with 27R series resistors
        let ok_code = format!(
            "{base_defs}
module top ();
    (* diffpair = \"USB_CON\" *)
    wire USB_CON_P;
    (* diffpair = \"USB_CON\" *)
    wire USB_CON_N;
    (* diffpair = \"USB_MCU\" *)
    wire USB_MCU_P;
    (* diffpair = \"USB_MCU\" *)
    wire USB_MCU_N;
    USB_CONN J1 (.DP(USB_CON_P), .DN(USB_CON_N));
    RES R1 (.A(USB_CON_P), .B(USB_MCU_P));
    RES R2 (.A(USB_CON_N), .B(USB_MCU_N));
    MCU_IC U1 (.USB_DP(USB_MCU_P), .USB_DN(USB_MCU_N));
endmodule
"
        );
        let rep_ok = lint_source_files(&[parse("ok.v", &ok_code).unwrap()]);
        assert!(
            !rep_ok.diagnostics.iter().any(|d| d.code == "diffpair-mismatch"),
            "valid USB diffpair must not trigger diffpair-mismatch: {:?}",
            rep_ok.diagnostics
        );

        // 2. Reversed polarity at MCU port
        let bad_port_code = ok_code.replace(
            "MCU_IC U1 (.USB_DP(USB_MCU_P), .USB_DN(USB_MCU_N));",
            "MCU_IC U1 (.USB_DP(USB_MCU_N), .USB_DN(USB_MCU_P));",
        );
        let rep_port = lint_source_files(&[parse("bad_port.v", &bad_port_code).unwrap()]);
        assert!(
            rep_port.diagnostics.iter().any(|d| d.code == "diffpair-mismatch" && d.message.contains("polarity reversed")),
            "swapped MCU USB_DP/USB_DN must trigger diffpair-mismatch: {:?}",
            rep_port.diagnostics
        );

        // 3. Crossed polarity across series resistors
        let bad_series_code = ok_code
            .replace("RES R1 (.A(USB_CON_P), .B(USB_MCU_P));", "RES R1 (.A(USB_CON_P), .B(USB_MCU_N));")
            .replace("RES R2 (.A(USB_CON_N), .B(USB_MCU_N));", "RES R2 (.A(USB_CON_N), .B(USB_MCU_P));");
        let rep_series = lint_source_files(&[parse("bad_series.v", &bad_series_code).unwrap()]);
        assert!(
            rep_series.diagnostics.iter().any(|d| d.code == "diffpair-mismatch" && d.message.contains("opposite differential polarities")),
            "crossed series resistor between USB_CON and USB_MCU must trigger diffpair-mismatch: {:?}",
            rep_series.diagnostics
        );
    }

    #[test]
    fn test_issue25_diffpair_dp_dm_and_numbered_usbc_ports() {
        use std::collections::HashSet;

        // Unit tests for infer_port_polarity patterns
        let rp2350: HashSet<&str> = ["USB_DP", "USB_DM", "VCC", "GND"].into_iter().collect();
        assert_eq!(infer_port_polarity("USB_DP", &rp2350), Some(true));
        assert_eq!(infer_port_polarity("USB_DM", &rp2350), Some(false));
        assert_eq!(infer_port_polarity("VCC", &rp2350), None);

        let usbc: HashSet<&str> = ["DP1", "DN1", "DP2", "DN2", "CC1", "CC2", "SBU1", "SBU2"]
            .into_iter()
            .collect();
        assert_eq!(infer_port_polarity("DP1", &usbc), Some(true));
        assert_eq!(infer_port_polarity("DN1", &usbc), Some(false));
        assert_eq!(infer_port_polarity("DP2", &usbc), Some(true));
        assert_eq!(infer_port_polarity("DN2", &usbc), Some(false));
        assert_eq!(infer_port_polarity("CC1", &usbc), None);
        assert_eq!(infer_port_polarity("CC2", &usbc), None);

        let numbered_dm: HashSet<&str> = ["DP1", "DM1", "D_P", "D_M"].into_iter().collect();
        assert_eq!(infer_port_polarity("DP1", &numbered_dm), Some(true));
        assert_eq!(infer_port_polarity("DM1", &numbered_dm), Some(false));
        assert_eq!(infer_port_polarity("D_P", &numbered_dm), Some(true));
        assert_eq!(infer_port_polarity("D_M", &numbered_dm), Some(false));

        // Lint tests with RP2350B (USB_DP/USB_DM) and USB-C receptacle (DP1/DN1 + DP2/DN2)
        let base_code = r#"
(* prefix = "J", footprint = "USB_C_16P" *)
module USBC (
    (* pad = "A6", etype = "bidirectional" *) inout DP1,
    (* pad = "A7", etype = "bidirectional" *) inout DN1,
    (* pad = "B6", etype = "bidirectional" *) inout DP2,
    (* pad = "B7", etype = "bidirectional" *) inout DN2
);
endmodule
(* prefix = "U", footprint = "QFN-80" *)
module RP2350B (
    (* pad = "1", etype = "bidirectional" *) inout USB_DP,
    (* pad = "2", etype = "bidirectional" *) inout USB_DM
);
endmodule
module top ();
    (* diffpair = "USB_D" *)
    wire USB_D_P;
    (* diffpair = "USB_D" *)
    wire USB_D_N;
    USBC J1 (.DP1(USB_D_P), .DN1(USB_D_N), .DP2(USB_D_P), .DN2(USB_D_N));
    RP2350B U_MCU (.USB_DP(USB_D_P), .USB_DM(USB_D_N));
endmodule
"#;
        let rep_ok = lint_source_files(&[parse("ok.v", base_code).unwrap()]);
        assert!(
            !rep_ok.diagnostics.iter().any(|d| d.code == "diffpair-mismatch"),
            "valid RP2350B + USB-C wiring must pass: {:?}",
            rep_ok.diagnostics
        );

        let swapped_mcu = base_code.replace(
            "RP2350B U_MCU (.USB_DP(USB_D_P), .USB_DM(USB_D_N));",
            "RP2350B U_MCU (.USB_DP(USB_D_N), .USB_DM(USB_D_P));",
        );
        let rep_mcu = lint_source_files(&[parse("swapped_mcu.v", &swapped_mcu).unwrap()]);
        assert!(
            rep_mcu.diagnostics.iter().any(|d| d.code == "diffpair-mismatch"),
            "swapped RP2350B USB_DP/USB_DM must fail lint: {:?}",
            rep_mcu.diagnostics
        );

        let swapped_usbc = base_code.replace(
            "USBC J1 (.DP1(USB_D_P), .DN1(USB_D_N), .DP2(USB_D_P), .DN2(USB_D_N));",
            "USBC J1 (.DP1(USB_D_P), .DN1(USB_D_N), .DP2(USB_D_N), .DN2(USB_D_P));",
        );
        let rep_usbc = lint_source_files(&[parse("swapped_usbc.v", &swapped_usbc).unwrap()]);
        assert!(
            rep_usbc.diagnostics.iter().any(|d| d.code == "diffpair-mismatch" && d.message.contains("DP2")),
            "swapped USB-C DP2/DN2 must fail lint: {:?}",
            rep_usbc.diagnostics
        );
    }
}
