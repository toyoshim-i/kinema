use kinema_elab::ir::{ComponentPad, FlatNetlistIR};
use kinema_kicad::pcb_parser::{PcbBoard, PcbFootprint, PcbPad, PcbSegment};
use kinema_kicad::rules_gen::{
    parse_strict_length_mm, resolve_physical_rules, ResolvedDiffPairRule, ResolvedLengthRule,
    ResolvedSkewRule,
};
use kinema_lint::codes;
use kinema_lint::diagnostic::{Diagnostic, Related, Subject};
use kinema_syntax::ast::SourceLocation;
use kinema_syntax::project::RulesSection;
use std::collections::{BTreeMap, HashMap, HashSet};

const EPS: f64 = 1e-6;

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

#[derive(Debug, Clone, Default)]
pub struct NetRouteStats {
    pub copper_mm: f64,
    pub via_count: usize,
    pub via_mm: f64,
    pub total_mm: f64,
    pub segment_count: usize,
    pub arc_count: usize,
}

impl NetRouteStats {
    pub fn is_routed(&self) -> bool {
        self.segment_count > 0 || self.arc_count > 0 || self.via_count > 0
    }
}

pub fn compute_net_route_stats(board: &PcbBoard) -> BTreeMap<String, NetRouteStats> {
    let mut map: BTreeMap<String, NetRouteStats> = BTreeMap::new();

    for seg in &board.segments {
        if seg.net_name.is_empty() {
            continue;
        }
        let entry = map.entry(seg.net_name.clone()).or_default();
        entry.copper_mm += seg.length();
        entry.segment_count += 1;
    }

    for arc in &board.arcs {
        if arc.net_name.is_empty() {
            continue;
        }
        let entry = map.entry(arc.net_name.clone()).or_default();
        entry.copper_mm += arc.length();
        entry.arc_count += 1;
    }

    for via in &board.vias {
        if via.net_name.is_empty() {
            continue;
        }
        let entry = map.entry(via.net_name.clone()).or_default();
        entry.via_count += 1;
        entry.via_mm += board.board_thickness;
    }

    for stats in map.values_mut() {
        stats.total_mm = stats.copper_mm + stats.via_mm;
    }

    map
}

/// Validate `[rules.length.*]`, `[rules.skew.*]`, and `[rules.diffpair.*]` against the elaborated IR.
pub fn validate_rules_config(
    ir: &FlatNetlistIR,
    rules_section: Option<&RulesSection>,
    stage: &str,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    if let Err(errors) = resolve_physical_rules(ir, rules_section) {
        for err in errors {
            diags.push(Diagnostic {
                stage: stage.into(),
                code: codes::RULE_CONFIG_INVALID.into(),
                severity: "error".into(),
                location: Some(SourceLocation {
                    file: "kinema.toml".into(),
                    line: 1,
                    col: 1,
                }),
                subject: Subject {
                    kind: "rule".into(),
                    name: Some(format!("{}.{}", err.rule_kind, err.rule_name)),
                    path: Some(format!("rules.{}.{}", err.rule_kind, err.rule_name)),
                    id: None,
                    ref_des: None,
                    pad: None,
                },
                related: vec![],
                expected: None,
                actual: None,
                fix: Some("Fix the rule selector or unit in kinema.toml".into()),
                message: err.to_string(),
            });
        }
    }
    diags
}

/// Check differential pair polarity on the elaborated `FlatNetlistIR` (#25):
/// - Every leaf component pad with complementary polarity port naming (`USB_DP`/`USB_DM`,
///   `DP1`/`DN1`, `D_P`/`D_N`, etc.) must match the polarity of the differential pair net.
/// - Every 2-pad series component bridging two distinct differential pairs must preserve polarity
///   (catching cross-module series resistors whose upstream pair was declared in a parent module).
pub fn check_ir_diffpair_polarity(ir: &FlatNetlistIR, stage: &str) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    if ir.diffpairs.is_empty() {
        return diags;
    }

    let mut net_to_dp: HashMap<&str, (&str, bool)> = HashMap::new();
    for dp in &ir.diffpairs {
        net_to_dp.insert(dp.positive_net.as_str(), (dp.name.as_str(), true));
        net_to_dp.insert(dp.negative_net.as_str(), (dp.name.as_str(), false));
    }

    let mut pad_to_net: HashMap<(&str, &str), &str> = HashMap::new();
    for net in &ir.nets {
        for pad in &net.pads {
            pad_to_net.insert(
                (pad.component_path.as_str(), pad.pad_number.as_str()),
                net.name.as_str(),
            );
        }
    }

    for comp in &ir.components {
        let all_ports: HashSet<&str> = comp.pads.iter().map(|p| p.port_name.as_str()).collect();
        let mut bridged: Vec<(&str, &str, bool)> = Vec::new();

        for pad in &comp.pads {
            let Some(&net_name) = pad_to_net.get(&(comp.path.as_str(), pad.pad_number.as_str()))
            else {
                continue;
            };
            let Some(&(pair_name, net_is_pos)) = net_to_dp.get(net_name) else {
                continue;
            };

            if let Some(port_is_pos) =
                kinema_lint::infer_port_polarity(&pad.port_name, &all_ports)
            {
                if net_is_pos != port_is_pos {
                    let expected_pol = if port_is_pos {
                        "positive (_P)"
                    } else {
                        "negative (_N)"
                    };
                    let actual_pol = if net_is_pos {
                        "positive (_P)"
                    } else {
                        "negative (_N)"
                    };
                    diags.push(Diagnostic {
                        stage: stage.into(),
                        code: codes::DIFFPAIR_MISMATCH.into(),
                        severity: "error".into(),
                        location: None,
                        subject: Subject {
                            kind: "pin".into(),
                            name: Some(format!("{}.{}", comp.refdes, pad.port_name)),
                            path: Some(format!("{}.{}", comp.path, pad.port_name)),
                            id: Some(comp.identity_key.clone()),
                            ref_des: Some(comp.refdes.clone()),
                            pad: Some(pad.pad_number.clone()),
                        },
                        related: vec![Related {
                            role: "diffpair".into(),
                            name: Some(pair_name.to_string()),
                            location: None,
                        }],
                        expected: Some(serde_json::json!({
                            "pair": pair_name,
                            "polarity": expected_pol,
                        })),
                        actual: Some(serde_json::json!({
                            "net": net_name,
                            "polarity": actual_pol,
                        })),
                        fix: Some(format!(
                            "Connect the {} member of differential pair '{}' to {}.{}",
                            expected_pol, pair_name, comp.refdes, pad.port_name
                        )),
                        message: format!(
                            "Differential pair '{}' polarity reversed at {}.{} ({}): {} net '{}' connected to {} port '{}'",
                            pair_name, comp.refdes, pad.port_name, comp.path, actual_pol, net_name, expected_pol, pad.port_name
                        ),
                    });
                }
            }

            if comp.pads.len() == 2 {
                bridged.push((pair_name, net_name, net_is_pos));
            }
        }

        if comp.pads.len() == 2 && bridged.len() == 2 {
            let (p0, n0, pos0) = bridged[0];
            let (p1, n1, pos1) = bridged[1];
            if p0 != p1 && pos0 != pos1 {
                diags.push(Diagnostic {
                    stage: stage.into(),
                    code: codes::DIFFPAIR_MISMATCH.into(),
                    severity: "error".into(),
                    location: None,
                    subject: Subject {
                        kind: "component".into(),
                        name: Some(comp.refdes.clone()),
                        path: Some(comp.path.clone()),
                        id: Some(comp.identity_key.clone()),
                        ref_des: Some(comp.refdes.clone()),
                        pad: None,
                    },
                    related: vec![
                        Related {
                            role: "endpoint-a".into(),
                            name: Some(format!("{} ({})", n0, p0)),
                            location: None,
                        },
                        Related {
                            role: "endpoint-b".into(),
                            name: Some(format!("{} ({})", n1, p1)),
                            location: None,
                        },
                    ],
                    expected: Some(serde_json::json!(
                        "matching polarity across series component"
                    )),
                    actual: Some(serde_json::json!({ "from": n0, "to": n1 })),
                    fix: Some(format!(
                        "Connect matching polarity nets across series component '{}' ({}) (positive-to-positive and negative-to-negative)",
                        comp.refdes, comp.path
                    )),
                    message: format!(
                        "Series component '{}' ({}) bridges opposite differential polarities: '{}' ({}) to '{}' ({})",
                        comp.refdes, comp.path, n0, p0, n1, p1
                    ),
                });
            }
        }
    }

    diags
}

/// Run all physical board verification checks:
/// - Bounded `(* nearby = "<dist>" *)` decoupling pad-centre distance (#19)
/// - Differential pair polarity & opt-in width/gap/skew geometry (#20, #25)
/// - Maximum/minimum routed length rules (#21)
/// - Matched group skew rules (#22)
pub fn check_physical_constraints(
    ir: &FlatNetlistIR,
    board: &PcbBoard,
    comp_to_pcb: &HashMap<String, &PcbFootprint>,
    pcb_pad_to_net: &HashMap<(String, String), String>,
    rules_section: Option<&RulesSection>,
    diags: &mut Vec<Diagnostic>,
) {
    // 1. Bounded nearby / decoupling distance (#19)
    check_nearby_distances(ir, comp_to_pcb, diags);

    // 2. Differential pair IR & board-level polarity checks (#20, #25)
    diags.extend(check_ir_diffpair_polarity(ir, "equiv"));
    check_diffpair_board_polarity(ir, pcb_pad_to_net, diags);

    // 3. Rules-driven checks (#20, #21, #22)
    let resolved = match resolve_physical_rules(ir, rules_section) {
        Ok(r) => r,
        Err(errors) => {
            for err in errors {
                diags.push(Diagnostic {
                    stage: "equiv".into(),
                    code: codes::RULE_CONFIG_INVALID.into(),
                    severity: "error".into(),
                    location: Some(SourceLocation {
                        file: "kinema.toml".into(),
                        line: 1,
                        col: 1,
                    }),
                    subject: Subject {
                        kind: "rule".into(),
                        name: Some(format!("{}.{}", err.rule_kind, err.rule_name)),
                        path: Some(format!("rules.{}.{}", err.rule_kind, err.rule_name)),
                        id: None,
                        ref_des: None,
                        pad: None,
                    },
                    related: vec![],
                    expected: None,
                    actual: None,
                    fix: Some("Fix the rule selector or unit in kinema.toml".into()),
                    message: err.to_string(),
                });
            }
            return;
        }
    };

    if resolved.length.is_empty() && resolved.skew.is_empty() && resolved.diffpair.is_empty() {
        return;
    }

    let route_stats = compute_net_route_stats(board);

    for rule in &resolved.length {
        check_length_rule(rule, board.board_thickness, &route_stats, diags);
    }

    for rule in &resolved.skew {
        check_skew_rule(rule, &route_stats, diags);
    }

    for rule in &resolved.diffpair {
        check_diffpair_geometry_rule(rule, ir, board, comp_to_pcb, &route_stats, diags);
    }
}

#[derive(Debug, Clone)]
struct ResolvedBoardPad<'a> {
    ir_pad: &'a ComponentPad,
    pcb_pad: &'a PcbPad,
    fp_layer: &'a str,
}

impl<'a> ResolvedBoardPad<'a> {
    fn side_label(&self) -> String {
        let has_f = self
            .pcb_pad
            .layers
            .iter()
            .any(|l| l == "F.Cu" || l == "*.Cu");
        let has_b = self
            .pcb_pad
            .layers
            .iter()
            .any(|l| l == "B.Cu" || l == "*.Cu");
        match (has_f, has_b) {
            (true, true) => "*.Cu".to_string(),
            (true, false) => "F.Cu".to_string(),
            (false, true) => "B.Cu".to_string(),
            (false, false) => {
                if self.fp_layer.is_empty() {
                    "F.Cu".to_string()
                } else {
                    self.fp_layer.to_string()
                }
            }
        }
    }

    fn shares_copper_side(&self, other: &ResolvedBoardPad<'_>) -> bool {
        let a = self.side_label();
        let b = other.side_label();
        a == "*.Cu" || b == "*.Cu" || a == b
    }
}

fn check_nearby_distances(
    ir: &FlatNetlistIR,
    comp_to_pcb: &HashMap<String, &PcbFootprint>,
    diags: &mut Vec<Diagnostic>,
) {
    // Build fast lookup from component_path/ref -> identity_key
    let mut comp_id_by_path: HashMap<&str, &str> = HashMap::new();
    let mut comp_id_by_ref: HashMap<&str, &str> = HashMap::new();
    for comp in &ir.components {
        comp_id_by_path.insert(comp.path.as_str(), comp.identity_key.as_str());
        comp_id_by_ref.insert(comp.refdes.as_str(), comp.identity_key.as_str());
    }

    for group in &ir.nearby_groups {
        let Some(limit_str) = &group.max_distance else {
            continue;
        };
        let Ok(limit_mm) = parse_strict_length_mm(limit_str, false) else {
            continue;
        };

        let mut resolved_pads: Vec<ResolvedBoardPad<'_>> = Vec::new();
        for pad in &group.pads {
            let cid = comp_id_by_path
                .get(pad.component_path.as_str())
                .or_else(|| comp_id_by_ref.get(pad.component_ref.as_str()))
                .copied();
            let Some(cid) = cid else {
                continue;
            };
            let Some(fp) = comp_to_pcb.get(cid) else {
                continue;
            };
            if let Some(pcb_pad) = fp.pads.iter().find(|p| p.pad_number == pad.pad_number) {
                resolved_pads.push(ResolvedBoardPad {
                    ir_pad: pad,
                    pcb_pad,
                    fp_layer: fp.layer.as_str(),
                });
            }
        }

        if resolved_pads.len() < 2 {
            continue;
        }

        // Select anchor pads (decouple="required" first, else power_in/power_out) so that
        // a supply pin with multiple bypass caps checks each cap against the supply pin.
        let mut anchors: Vec<usize> = resolved_pads
            .iter()
            .enumerate()
            .filter(|(_, p)| p.ir_pad.decouple_required)
            .map(|(i, _)| i)
            .collect();
        if anchors.is_empty() {
            anchors = resolved_pads
                .iter()
                .enumerate()
                .filter(|(_, p)| p.ir_pad.etype == "power_in" || p.ir_pad.etype == "power_out")
                .map(|(i, _)| i)
                .collect();
        }

        let mut pairs: Vec<(usize, usize)> = Vec::new();
        let non_anchors: Vec<usize> = (0..resolved_pads.len())
            .filter(|i| !anchors.contains(i))
            .collect();

        if !anchors.is_empty() && !non_anchors.is_empty() {
            for &a in &anchors {
                for &b in &non_anchors {
                    pairs.push((a, b));
                }
            }
        } else {
            for i in 0..resolved_pads.len() {
                for j in (i + 1)..resolved_pads.len() {
                    pairs.push((i, j));
                }
            }
        }

        for (ia, ib) in pairs {
            let a = &resolved_pads[ia];
            let b = &resolved_pads[ib];
            let dist_mm = (a.pcb_pad.x - b.pcb_pad.x).hypot(a.pcb_pad.y - b.pcb_pad.y);
            if dist_mm > limit_mm + EPS {
                let side_a = a.side_label();
                let side_b = b.side_label();
                let same_side = a.shares_copper_side(b);
                let side_note = if same_side {
                    String::new()
                } else {
                    format!(" (opposite sides: {} vs {}, XY projection)", side_a, side_b)
                };

                diags.push(Diagnostic {
                    stage: "equiv".into(),
                    code: codes::NEARBY_DISTANCE.into(),
                    severity: "error".into(),
                    location: None,
                    subject: Subject {
                        kind: "hub".into(),
                        name: Some(group.hub_wire.clone()),
                        path: Some(group.hub_wire.clone()),
                        id: None,
                        ref_des: Some(a.ir_pad.component_ref.clone()),
                        pad: Some(a.ir_pad.pad_number.clone()),
                    },
                    related: vec![
                        Related {
                            role: "supply-pad".into(),
                            name: Some(format!(
                                "{}.{} ({}) @ ({:.3}, {:.3}) [{}]",
                                a.ir_pad.component_ref,
                                a.ir_pad.pad_number,
                                a.ir_pad.port_name,
                                a.pcb_pad.x,
                                a.pcb_pad.y,
                                side_a
                            )),
                            location: None,
                        },
                        Related {
                            role: "member-pad".into(),
                            name: Some(format!(
                                "{}.{} ({}) @ ({:.3}, {:.3}) [{}]",
                                b.ir_pad.component_ref,
                                b.ir_pad.pad_number,
                                b.ir_pad.port_name,
                                b.pcb_pad.x,
                                b.pcb_pad.y,
                                side_b
                            )),
                            location: None,
                        },
                    ],
                    expected: Some(serde_json::json!({
                        "max_distance_mm": round4(limit_mm),
                        "limit": limit_str,
                        "metric": "planar_pad_center",
                    })),
                    actual: Some(serde_json::json!({
                        "distance_mm": round4(dist_mm),
                        "metric": "planar_pad_center",
                        "same_side": same_side,
                        "from": {
                            "ref": a.ir_pad.component_ref,
                            "pad": a.ir_pad.pad_number,
                            "port": a.ir_pad.port_name,
                            "x_mm": round4(a.pcb_pad.x),
                            "y_mm": round4(a.pcb_pad.y),
                            "layer": side_a,
                        },
                        "to": {
                            "ref": b.ir_pad.component_ref,
                            "pad": b.ir_pad.pad_number,
                            "port": b.ir_pad.port_name,
                            "x_mm": round4(b.pcb_pad.x),
                            "y_mm": round4(b.pcb_pad.y),
                            "layer": side_b,
                        },
                    })),
                    fix: Some(format!(
                        "Move {} closer to {}.{} so planar pad-centre distance is at most {}",
                        b.ir_pad.component_ref, a.ir_pad.component_ref, a.ir_pad.pad_number, limit_str
                    )),
                    message: format!(
                        "Planar pad-centre distance between {}.{} and {}.{} is {:.2}mm, exceeding limit {} on nearby hub '{}'{}",
                        a.ir_pad.component_ref,
                        a.ir_pad.pad_number,
                        b.ir_pad.component_ref,
                        b.ir_pad.pad_number,
                        dist_mm,
                        limit_str,
                        group.hub_wire,
                        side_note,
                    ),
                });
            }
        }
    }
}

fn check_length_rule(
    rule: &ResolvedLengthRule,
    board_thickness: f64,
    route_stats: &BTreeMap<String, NetRouteStats>,
    diags: &mut Vec<Diagnostic>,
) {
    for net_name in &rule.selected_nets {
        let Some(stats) = route_stats.get(net_name) else {
            continue;
        };
        if !stats.is_routed() {
            continue;
        }

        if let (Some(max_mm), Some(max_str)) = (rule.max_mm, &rule.max_str) {
            if stats.total_mm > max_mm + EPS {
                diags.push(Diagnostic {
                    stage: "equiv".into(),
                    code: codes::LENGTH_EXCEEDED.into(),
                    severity: "error".into(),
                    location: None,
                    subject: Subject {
                        kind: "net".into(),
                        name: Some(net_name.clone()),
                        path: Some(format!("rules.length.{}", rule.name)),
                        id: None,
                        ref_des: None,
                        pad: None,
                    },
                    related: vec![Related {
                        role: "rule".into(),
                        name: Some(rule.name.clone()),
                        location: None,
                    }],
                    expected: Some(serde_json::json!({
                        "rule": rule.name,
                        "max_mm": round4(max_mm),
                        "limit": max_str,
                    })),
                    actual: Some(serde_json::json!({
                        "total_mm": round4(stats.total_mm),
                        "copper_mm": round4(stats.copper_mm),
                        "via_count": stats.via_count,
                        "via_mm": round4(stats.via_mm),
                        "board_thickness_mm": round4(board_thickness),
                    })),
                    fix: Some(format!(
                        "Shorten routed trace length on net '{}' (or reduce via transitions) to at most {}",
                        net_name, max_str
                    )),
                    message: format!(
                        "Routed length of net '{}' is {:.2}mm ({:.2}mm copper + {} via(s) = {:.2}mm), exceeding max {} for rule '{}'",
                        net_name, stats.total_mm, stats.copper_mm, stats.via_count, stats.via_mm, max_str, rule.name
                    ),
                });
            }
        }

        if let (Some(min_mm), Some(min_str)) = (rule.min_mm, &rule.min_str) {
            if stats.total_mm < min_mm - EPS {
                diags.push(Diagnostic {
                    stage: "equiv".into(),
                    code: codes::LENGTH_EXCEEDED.into(),
                    severity: "error".into(),
                    location: None,
                    subject: Subject {
                        kind: "net".into(),
                        name: Some(net_name.clone()),
                        path: Some(format!("rules.length.{}", rule.name)),
                        id: None,
                        ref_des: None,
                        pad: None,
                    },
                    related: vec![Related {
                        role: "rule".into(),
                        name: Some(rule.name.clone()),
                        location: None,
                    }],
                    expected: Some(serde_json::json!({
                        "rule": rule.name,
                        "min_mm": round4(min_mm),
                        "limit": min_str,
                    })),
                    actual: Some(serde_json::json!({
                        "total_mm": round4(stats.total_mm),
                        "copper_mm": round4(stats.copper_mm),
                        "via_count": stats.via_count,
                        "via_mm": round4(stats.via_mm),
                        "board_thickness_mm": round4(board_thickness),
                    })),
                    fix: Some(format!(
                        "Extend routed trace length on net '{}' to at least {}",
                        net_name, min_str
                    )),
                    message: format!(
                        "Routed length of net '{}' is {:.2}mm, below min {} for rule '{}'",
                        net_name, stats.total_mm, min_str, rule.name
                    ),
                });
            }
        }
    }
}

fn check_skew_rule(
    rule: &ResolvedSkewRule,
    route_stats: &BTreeMap<String, NetRouteStats>,
    diags: &mut Vec<Diagnostic>,
) {
    let mut routed_lengths: Vec<(&str, f64)> = Vec::new();
    for net_name in &rule.selected_nets {
        if let Some(stats) = route_stats.get(net_name) {
            if stats.is_routed() {
                routed_lengths.push((net_name.as_str(), stats.total_mm));
            }
        }
    }

    if routed_lengths.len() < 2 {
        return;
    }

    let mut min_entry = routed_lengths[0];
    let mut max_entry = routed_lengths[0];
    for &entry in &routed_lengths[1..] {
        if entry.1 < min_entry.1 - EPS || ((entry.1 - min_entry.1).abs() <= EPS && entry.0 < min_entry.0) {
            min_entry = entry;
        }
        if entry.1 > max_entry.1 + EPS || ((entry.1 - max_entry.1).abs() <= EPS && entry.0 < max_entry.0) {
            max_entry = entry;
        }
    }

    let skew_mm = max_entry.1 - min_entry.1;
    if skew_mm > rule.max_mm + EPS {
        let member_lengths: BTreeMap<String, f64> = routed_lengths
            .iter()
            .map(|(n, l)| ((*n).to_string(), round4(*l)))
            .collect();

        diags.push(Diagnostic {
            stage: "equiv".into(),
            code: codes::SKEW_EXCEEDED.into(),
            severity: "error".into(),
            location: None,
            subject: Subject {
                kind: "net".into(),
                name: Some(rule.name.clone()),
                path: Some(format!("rules.skew.{}", rule.name)),
                id: None,
                ref_des: None,
                pad: None,
            },
            related: vec![
                Related {
                    role: "longest-net".into(),
                    name: Some(format!("{} ({:.2}mm)", max_entry.0, max_entry.1)),
                    location: None,
                },
                Related {
                    role: "shortest-net".into(),
                    name: Some(format!("{} ({:.2}mm)", min_entry.0, min_entry.1)),
                    location: None,
                },
            ],
            expected: Some(serde_json::json!({
                "rule": rule.name,
                "max_skew_mm": round4(rule.max_mm),
                "limit": rule.max_str,
            })),
            actual: Some(serde_json::json!({
                "skew_mm": round4(skew_mm),
                "longest": { "net": max_entry.0, "length_mm": round4(max_entry.1) },
                "shortest": { "net": min_entry.0, "length_mm": round4(min_entry.1) },
                "member_lengths_mm": member_lengths,
            })),
            fix: Some(format!(
                "Tune trace lengths in matched group '{}' (e.g. lengthen '{}' or shorten '{}') so skew is at most {}",
                rule.name, min_entry.0, max_entry.0, rule.max_str
            )),
            message: format!(
                "Skew for matched group '{}' is {:.2}mm (longest '{}' = {:.2}mm, shortest '{}' = {:.2}mm), exceeding limit {}",
                rule.name, skew_mm, max_entry.0, max_entry.1, min_entry.0, min_entry.1, rule.max_str
            ),
        });
    }
}

fn check_diffpair_board_polarity(
    ir: &FlatNetlistIR,
    pcb_pad_to_net: &HashMap<(String, String), String>,
    diags: &mut Vec<Diagnostic>,
) {
    if ir.diffpairs.is_empty() {
        return;
    }

    let mut comp_id_by_path: HashMap<&str, &str> = HashMap::new();
    let mut comp_id_by_ref: HashMap<&str, &str> = HashMap::new();
    for comp in &ir.components {
        comp_id_by_path.insert(comp.path.as_str(), comp.identity_key.as_str());
        comp_id_by_ref.insert(comp.refdes.as_str(), comp.identity_key.as_str());
    }

    let net_by_name: HashMap<&str, &kinema_elab::ir::FlatNet> =
        ir.nets.iter().map(|n| (n.name.as_str(), n)).collect();

    for dp in &ir.diffpairs {
        let mut swapped_pads: Vec<(String, String, String)> = Vec::new(); // (ref.pad, expected_net, actual_net)

        if let Some(pos_ir) = net_by_name.get(dp.positive_net.as_str()) {
            for pad in &pos_ir.pads {
                let cid = comp_id_by_path
                    .get(pad.component_path.as_str())
                    .or_else(|| comp_id_by_ref.get(pad.component_ref.as_str()))
                    .copied();
                if let Some(cid) = cid {
                    if let Some(actual) = pcb_pad_to_net.get(&(cid.to_string(), pad.pad_number.clone())) {
                        if actual == &dp.negative_net {
                            swapped_pads.push((
                                format!("{}.{}", pad.component_ref, pad.pad_number),
                                dp.positive_net.clone(),
                                actual.clone(),
                            ));
                        }
                    }
                }
            }
        }

        if let Some(neg_ir) = net_by_name.get(dp.negative_net.as_str()) {
            for pad in &neg_ir.pads {
                let cid = comp_id_by_path
                    .get(pad.component_path.as_str())
                    .or_else(|| comp_id_by_ref.get(pad.component_ref.as_str()))
                    .copied();
                if let Some(cid) = cid {
                    if let Some(actual) = pcb_pad_to_net.get(&(cid.to_string(), pad.pad_number.clone())) {
                        if actual == &dp.positive_net {
                            swapped_pads.push((
                                format!("{}.{}", pad.component_ref, pad.pad_number),
                                dp.negative_net.clone(),
                                actual.clone(),
                            ));
                        }
                    }
                }
            }
        }

        if !swapped_pads.is_empty() {
            swapped_pads.sort();
            let related: Vec<Related> = swapped_pads
                .iter()
                .map(|(p, exp, act)| Related {
                    role: "reversed-pad".into(),
                    name: Some(format!("{} (expected '{}', actual '{}')", p, exp, act)),
                    location: None,
                })
                .collect();
            let pad_summary = swapped_pads
                .iter()
                .map(|(p, _, _)| p.as_str())
                .collect::<Vec<_>>()
                .join(", ");

            diags.push(Diagnostic {
                stage: "equiv".into(),
                code: codes::DIFFPAIR_MISMATCH.into(),
                severity: "error".into(),
                location: None,
                subject: Subject {
                    kind: "net".into(),
                    name: Some(dp.name.clone()),
                    path: Some(dp.name.clone()),
                    id: None,
                    ref_des: None,
                    pad: None,
                },
                related,
                expected: Some(serde_json::json!({
                    "pair": dp.name,
                    "positive_net": dp.positive_net,
                    "negative_net": dp.negative_net,
                })),
                actual: Some(serde_json::json!({
                    "constraint": "polarity",
                    "swapped_pads": swapped_pads.iter().map(|(p, exp, act)| serde_json::json!({
                        "pad": p,
                        "expected_net": exp,
                        "actual_net": act,
                    })).collect::<Vec<_>>(),
                })),
                fix: Some(format!(
                    "Swap the reversed pad assignments for differential pair '{}' on PCB (positive '{}', negative '{}')",
                    dp.name, dp.positive_net, dp.negative_net
                )),
                message: format!(
                    "Differential pair '{}' has reversed polarity on PCB at pad(s) [{}]",
                    dp.name, pad_summary
                ),
            });
        }
    }
}

fn point_to_segment_distance(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    if len2 <= 1e-12 {
        return (px - ax).hypot(py - ay);
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
    let proj_x = ax + t * dx;
    let proj_y = ay + t * dy;
    (px - proj_x).hypot(py - proj_y)
}

fn segments_intersect(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> bool {
    let cross = |o: (f64, f64), u: (f64, f64), v: (f64, f64)| -> f64 {
        (u.0 - o.0) * (v.1 - o.1) - (u.1 - o.1) * (v.0 - o.0)
    };
    let d1 = cross(c, d, a);
    let d2 = cross(c, d, b);
    let d3 = cross(a, b, c);
    let d4 = cross(a, b, d);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

fn segment_to_segment_distance(a: &PcbSegment, b: &PcbSegment) -> f64 {
    if segments_intersect(
        (a.start_x, a.start_y),
        (a.end_x, a.end_y),
        (b.start_x, b.start_y),
        (b.end_x, b.end_y),
    ) {
        return 0.0;
    }
    let d1 = point_to_segment_distance(a.start_x, a.start_y, b.start_x, b.start_y, b.end_x, b.end_y);
    let d2 = point_to_segment_distance(a.end_x, a.end_y, b.start_x, b.start_y, b.end_x, b.end_y);
    let d3 = point_to_segment_distance(b.start_x, b.start_y, a.start_x, a.start_y, a.end_x, a.end_y);
    let d4 = point_to_segment_distance(b.end_x, b.end_y, a.start_x, a.start_y, a.end_x, a.end_y);
    d1.min(d2).min(d3).min(d4)
}

fn is_within_pad_escape(px: f64, py: f64, pad_coords: &[(f64, f64)], escape_mm: f64) -> bool {
    if escape_mm <= EPS {
        return false;
    }
    pad_coords
        .iter()
        .any(|&(x, y)| (px - x).hypot(py - y) <= escape_mm + EPS)
}

fn collect_net_pad_coords(
    ir: &FlatNetlistIR,
    net_name: &str,
    comp_to_pcb: &HashMap<String, &PcbFootprint>,
) -> Vec<(f64, f64)> {
    let mut coords = Vec::new();
    let Some(ir_net) = ir.nets.iter().find(|n| n.name == net_name) else {
        return coords;
    };
    for pad in &ir_net.pads {
        let comp = ir
            .components
            .iter()
            .find(|c| c.path == pad.component_path || c.refdes == pad.component_ref);
        if let Some(comp) = comp {
            if let Some(fp) = comp_to_pcb.get(&comp.identity_key) {
                if let Some(pcb_pad) = fp.pads.iter().find(|p| p.pad_number == pad.pad_number) {
                    coords.push((pcb_pad.x, pcb_pad.y));
                }
            }
        }
    }
    coords
}

fn check_diffpair_geometry_rule(
    rule: &ResolvedDiffPairRule,
    ir: &FlatNetlistIR,
    board: &PcbBoard,
    comp_to_pcb: &HashMap<String, &PcbFootprint>,
    route_stats: &BTreeMap<String, NetRouteStats>,
    diags: &mut Vec<Diagnostic>,
) {
    for dp in &rule.pairs {
        let pos_segs: Vec<&PcbSegment> = board
            .segments
            .iter()
            .filter(|s| s.net_name == dp.positive_net)
            .collect();
        let neg_segs: Vec<&PcbSegment> = board
            .segments
            .iter()
            .filter(|s| s.net_name == dp.negative_net)
            .collect();

        let pos_pads = collect_net_pad_coords(ir, &dp.positive_net, comp_to_pcb);
        let neg_pads = collect_net_pad_coords(ir, &dp.negative_net, comp_to_pcb);

        // 1. Track width bounds on P and N (segments and arcs)
        for (net_name, segs, pads) in [
            (&dp.positive_net, &pos_segs, &pos_pads),
            (&dp.negative_net, &neg_segs, &neg_pads),
        ] {
            let net_arcs: Vec<&kinema_kicad::pcb_parser::PcbArc> = board
                .arcs
                .iter()
                .filter(|a| a.net_name == *net_name)
                .collect();

            if let (Some(min_w), Some(min_w_str)) = (rule.min_width_mm, &rule.min_width_str) {
                let mut worst: Option<(f64, String, f64, f64)> = None;
                for &seg in segs {
                    let mx = 0.5 * (seg.start_x + seg.end_x);
                    let my = 0.5 * (seg.start_y + seg.end_y);
                    if is_within_pad_escape(mx, my, pads, rule.pad_escape_mm) {
                        continue;
                    }
                    if seg.width < min_w - EPS && worst.as_ref().is_none_or(|(w, _, _, _)| seg.width < *w) {
                        worst = Some((seg.width, seg.layer.clone(), mx, my));
                    }
                }
                for &arc in &net_arcs {
                    if is_within_pad_escape(arc.mid_x, arc.mid_y, pads, rule.pad_escape_mm) {
                        continue;
                    }
                    if arc.width < min_w - EPS && worst.as_ref().is_none_or(|(w, _, _, _)| arc.width < *w) {
                        worst = Some((arc.width, arc.layer.clone(), arc.mid_x, arc.mid_y));
                    }
                }
                if let Some((w, layer, mx, my)) = worst {
                    diags.push(Diagnostic {
                        stage: "equiv".into(),
                        code: codes::DIFFPAIR_MISMATCH.into(),
                        severity: "error".into(),
                        location: None,
                        subject: Subject {
                            kind: "net".into(),
                            name: Some(dp.name.clone()),
                            path: Some(format!("rules.diffpair.{}", rule.name)),
                            id: None,
                            ref_des: None,
                            pad: None,
                        },
                        related: vec![Related {
                            role: "segment".into(),
                            name: Some(format!(
                                "{} on {} @ ({:.3}, {:.3})",
                                net_name, layer, mx, my
                            )),
                            location: None,
                        }],
                        expected: Some(serde_json::json!({
                            "rule": rule.name,
                            "pair": dp.name,
                            "constraint": "min_width",
                            "min_width_mm": round4(min_w),
                            "limit": min_w_str,
                        })),
                        actual: Some(serde_json::json!({
                            "net": net_name,
                            "width_mm": round4(w),
                            "layer": layer,
                            "x_mm": round4(mx),
                            "y_mm": round4(my),
                        })),
                        fix: Some(format!(
                            "Widen routed track on '{}' to at least {}",
                            net_name, min_w_str
                        )),
                        message: format!(
                            "Differential pair '{}' (net '{}') track width is {:.3}mm on {} at ({:.2}, {:.2}), below min_width {} (rule '{}')",
                            dp.name, net_name, w, layer, mx, my, min_w_str, rule.name
                        ),
                    });
                }
            }

            if let (Some(max_w), Some(max_w_str)) = (rule.max_width_mm, &rule.max_width_str) {
                let mut worst: Option<(f64, String, f64, f64)> = None;
                for &seg in segs {
                    let mx = 0.5 * (seg.start_x + seg.end_x);
                    let my = 0.5 * (seg.start_y + seg.end_y);
                    if is_within_pad_escape(mx, my, pads, rule.pad_escape_mm) {
                        continue;
                    }
                    if seg.width > max_w + EPS && worst.as_ref().is_none_or(|(w, _, _, _)| seg.width > *w) {
                        worst = Some((seg.width, seg.layer.clone(), mx, my));
                    }
                }
                for &arc in &net_arcs {
                    if is_within_pad_escape(arc.mid_x, arc.mid_y, pads, rule.pad_escape_mm) {
                        continue;
                    }
                    if arc.width > max_w + EPS && worst.as_ref().is_none_or(|(w, _, _, _)| arc.width > *w) {
                        worst = Some((arc.width, arc.layer.clone(), arc.mid_x, arc.mid_y));
                    }
                }
                if let Some((w, layer, mx, my)) = worst {
                    diags.push(Diagnostic {
                        stage: "equiv".into(),
                        code: codes::DIFFPAIR_MISMATCH.into(),
                        severity: "error".into(),
                        location: None,
                        subject: Subject {
                            kind: "net".into(),
                            name: Some(dp.name.clone()),
                            path: Some(format!("rules.diffpair.{}", rule.name)),
                            id: None,
                            ref_des: None,
                            pad: None,
                        },
                        related: vec![Related {
                            role: "segment".into(),
                            name: Some(format!(
                                "{} on {} @ ({:.3}, {:.3})",
                                net_name, layer, mx, my
                            )),
                            location: None,
                        }],
                        expected: Some(serde_json::json!({
                            "rule": rule.name,
                            "pair": dp.name,
                            "constraint": "max_width",
                            "max_width_mm": round4(max_w),
                            "limit": max_w_str,
                        })),
                        actual: Some(serde_json::json!({
                            "net": net_name,
                            "width_mm": round4(w),
                            "layer": layer,
                            "x_mm": round4(mx),
                            "y_mm": round4(my),
                        })),
                        fix: Some(format!(
                            "Narrow routed track on '{}' to at most {}",
                            net_name, max_w_str
                        )),
                        message: format!(
                            "Differential pair '{}' (net '{}') track width is {:.3}mm on {} at ({:.2}, {:.2}), exceeding max_width {} (rule '{}')",
                            dp.name, net_name, w, layer, mx, my, max_w_str, rule.name
                        ),
                    });
                }
            }
        }

        // 2. Differential pair gap checks (same-layer edge-to-edge gap)
        if !pos_segs.is_empty() && !neg_segs.is_empty() {
            if let (Some(min_gap), Some(min_gap_str)) = (rule.min_gap_mm, &rule.min_gap_str) {
                let mut worst_min: Option<(f64, &PcbSegment, &PcbSegment)> = None;
                for &sp in &pos_segs {
                    let pmx = 0.5 * (sp.start_x + sp.end_x);
                    let pmy = 0.5 * (sp.start_y + sp.end_y);
                    if is_within_pad_escape(pmx, pmy, &pos_pads, rule.pad_escape_mm) {
                        continue;
                    }
                    for &sn in &neg_segs {
                        if sp.layer != sn.layer {
                            continue;
                        }
                        let nmx = 0.5 * (sn.start_x + sn.end_x);
                        let nmy = 0.5 * (sn.start_y + sn.end_y);
                        if is_within_pad_escape(nmx, nmy, &neg_pads, rule.pad_escape_mm) {
                            continue;
                        }
                        let center_d = segment_to_segment_distance(sp, sn);
                        let edge_gap = center_d - 0.5 * (sp.width + sn.width);
                        if edge_gap < min_gap - EPS
                            && worst_min.is_none_or(|(g, _, _)| edge_gap < g)
                        {
                            worst_min = Some((edge_gap, sp, sn));
                        }
                    }
                }
                if let Some((gap, sp, _sn)) = worst_min {
                    let mx = 0.5 * (sp.start_x + sp.end_x);
                    let my = 0.5 * (sp.start_y + sp.end_y);
                    diags.push(Diagnostic {
                        stage: "equiv".into(),
                        code: codes::DIFFPAIR_MISMATCH.into(),
                        severity: "error".into(),
                        location: None,
                        subject: Subject {
                            kind: "net".into(),
                            name: Some(dp.name.clone()),
                            path: Some(format!("rules.diffpair.{}", rule.name)),
                            id: None,
                            ref_des: None,
                            pad: None,
                        },
                        related: vec![Related {
                            role: "coupled-region".into(),
                            name: Some(format!("{} @ ({:.3}, {:.3})", sp.layer, mx, my)),
                            location: None,
                        }],
                        expected: Some(serde_json::json!({
                            "rule": rule.name,
                            "pair": dp.name,
                            "constraint": "min_gap",
                            "min_gap_mm": round4(min_gap),
                            "limit": min_gap_str,
                        })),
                        actual: Some(serde_json::json!({
                            "gap_mm": round4(gap),
                            "layer": sp.layer,
                            "x_mm": round4(mx),
                            "y_mm": round4(my),
                            "positive_net": dp.positive_net,
                            "negative_net": dp.negative_net,
                        })),
                        fix: Some(format!(
                            "Increase edge-to-edge gap between '{}' and '{}' to at least {}",
                            dp.positive_net, dp.negative_net, min_gap_str
                        )),
                        message: format!(
                            "Differential pair '{}' edge-to-edge gap is {:.3}mm on {} at ({:.2}, {:.2}), below min_gap {} (rule '{}')",
                            dp.name, gap, sp.layer, mx, my, min_gap_str, rule.name
                        ),
                    });
                }
            }

            if let (Some(max_gap), Some(max_gap_str)) = (rule.max_gap_mm, &rule.max_gap_str) {
                let measure_uncoupled = |src_segs: &[&PcbSegment],
                                         src_pads: &[(f64, f64)],
                                         partner_segs: &[&PcbSegment]|
                 -> (f64, Option<(f64, String, f64, f64)>) {
                    let mut uncoupled_len = 0.0;
                    let mut worst: Option<(f64, String, f64, f64)> = None;
                    let samples = [0.25, 0.50, 0.75];

                    for &sp in src_segs {
                        let seg_len = sp.length();
                        if seg_len <= 1e-4 {
                            continue;
                        }
                        let sample_weight = seg_len / samples.len() as f64;
                        for t in samples {
                            let sx = sp.start_x + t * (sp.end_x - sp.start_x);
                            let sy = sp.start_y + t * (sp.end_y - sp.start_y);
                            if is_within_pad_escape(sx, sy, src_pads, rule.pad_escape_mm) {
                                continue;
                            }
                            let mut nearest_gap = f64::INFINITY;
                            for &sn in partner_segs {
                                if sn.layer != sp.layer {
                                    continue;
                                }
                                let cd = point_to_segment_distance(
                                    sx, sy, sn.start_x, sn.start_y, sn.end_x, sn.end_y,
                                );
                                let eg = cd - 0.5 * (sp.width + sn.width);
                                if eg < nearest_gap {
                                    nearest_gap = eg;
                                }
                            }
                            if nearest_gap > max_gap + EPS {
                                uncoupled_len += sample_weight;
                                if worst.as_ref().is_none_or(|(g, _, _, _)| nearest_gap > *g) {
                                    worst = Some((nearest_gap, sp.layer.clone(), sx, sy));
                                }
                            }
                        }
                    }
                    (uncoupled_len, worst)
                };

                let (uncoupled_p, worst_p) = measure_uncoupled(&pos_segs, &pos_pads, &neg_segs);
                let (uncoupled_n, worst_n) = measure_uncoupled(&neg_segs, &neg_pads, &pos_segs);
                let (uncoupled_len, worst_max) = if uncoupled_n > uncoupled_p + EPS {
                    (uncoupled_n, worst_n)
                } else {
                    (uncoupled_p, worst_p)
                };

                if uncoupled_len > rule.max_uncoupled_mm + EPS {
                    if let Some((gap, layer, sx, sy)) = worst_max {
                        let gap_display = if gap.is_finite() {
                            format!("{:.3}mm", gap)
                        } else {
                            "uncoupled (no same-layer partner)".to_string()
                        };
                        diags.push(Diagnostic {
                            stage: "equiv".into(),
                            code: codes::DIFFPAIR_MISMATCH.into(),
                            severity: "error".into(),
                            location: None,
                            subject: Subject {
                                kind: "net".into(),
                                name: Some(dp.name.clone()),
                                path: Some(format!("rules.diffpair.{}", rule.name)),
                                id: None,
                                ref_des: None,
                                pad: None,
                            },
                            related: vec![Related {
                                role: "uncoupled-region".into(),
                                name: Some(format!("{} @ ({:.3}, {:.3})", layer, sx, sy)),
                                location: None,
                            }],
                            expected: Some(serde_json::json!({
                                "rule": rule.name,
                                "pair": dp.name,
                                "constraint": "max_gap",
                                "max_gap_mm": round4(max_gap),
                                "limit": max_gap_str,
                                "pad_escape_mm": round4(rule.pad_escape_mm),
                                "max_uncoupled_mm": round4(rule.max_uncoupled_mm),
                            })),
                            actual: Some(serde_json::json!({
                                "gap_mm": if gap.is_finite() { serde_json::json!(round4(gap)) } else { serde_json::Value::Null },
                                "uncoupled_length_mm": round4(uncoupled_len),
                                "layer": layer,
                                "x_mm": round4(sx),
                                "y_mm": round4(sy),
                                "positive_net": dp.positive_net,
                                "negative_net": dp.negative_net,
                            })),
                            fix: Some(format!(
                                "Route '{}' and '{}' coupled on the same layer with edge-to-edge gap at most {}",
                                dp.positive_net, dp.negative_net, max_gap_str
                            )),
                            message: format!(
                                "Differential pair '{}' edge-to-edge gap is {} on {} at ({:.2}, {:.2}) ({:.2}mm uncoupled), exceeding max_gap {} (rule '{}')",
                                dp.name, gap_display, layer, sx, sy, uncoupled_len, max_gap_str, rule.name
                            ),
                        });
                    }
                }
            }
        }

        // 3. Optional intra-pair skew check
        if let (Some(max_skew), Some(max_skew_str)) = (rule.max_skew_mm, &rule.max_skew_str) {
            if let (Some(sp), Some(sn)) = (
                route_stats.get(&dp.positive_net),
                route_stats.get(&dp.negative_net),
            ) {
                if sp.is_routed() && sn.is_routed() {
                    let skew = (sp.total_mm - sn.total_mm).abs();
                    if skew > max_skew + EPS {
                        diags.push(Diagnostic {
                            stage: "equiv".into(),
                            code: codes::DIFFPAIR_MISMATCH.into(),
                            severity: "error".into(),
                            location: None,
                            subject: Subject {
                                kind: "net".into(),
                                name: Some(dp.name.clone()),
                                path: Some(format!("rules.diffpair.{}", rule.name)),
                                id: None,
                                ref_des: None,
                                pad: None,
                            },
                            related: vec![
                                Related {
                                    role: "positive-net".into(),
                                    name: Some(format!("{} ({:.2}mm)", dp.positive_net, sp.total_mm)),
                                    location: None,
                                },
                                Related {
                                    role: "negative-net".into(),
                                    name: Some(format!("{} ({:.2}mm)", dp.negative_net, sn.total_mm)),
                                    location: None,
                                },
                            ],
                            expected: Some(serde_json::json!({
                                "rule": rule.name,
                                "pair": dp.name,
                                "constraint": "max_skew",
                                "max_skew_mm": round4(max_skew),
                                "limit": max_skew_str,
                            })),
                            actual: Some(serde_json::json!({
                                "skew_mm": round4(skew),
                                "positive_mm": round4(sp.total_mm),
                                "negative_mm": round4(sn.total_mm),
                            })),
                            fix: Some(format!(
                                "Match lengths of '{}' and '{}' within {}",
                                dp.positive_net, dp.negative_net, max_skew_str
                            )),
                            message: format!(
                                "Differential pair '{}' intra-pair skew is {:.2}mm ('{}' = {:.2}mm, '{}' = {:.2}mm), exceeding max_skew {} (rule '{}')",
                                dp.name, skew, dp.positive_net, sp.total_mm, dp.negative_net, sn.total_mm, max_skew_str, rule.name
                            ),
                        });
                    }
                }
            }
        }
    }
}
