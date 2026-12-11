use kinema_elab::ir::FlatNetlistIR;
use kinema_syntax::project::{NetclassConfig, RulesSection};
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default)]
struct ResolvedBoardRules {
    default_clearance: Option<f64>,
    default_track_width: Option<f64>,
    default_via_diameter: Option<f64>,
    default_via_drill: Option<f64>,
    min_clearance: Option<f64>,
    min_track_width: Option<f64>,
    min_via_diameter: Option<f64>,
    min_via_drill: Option<f64>,
    min_hole_to_hole: Option<f64>,
    min_copper_edge_clearance: Option<f64>,
}

fn parse_length_mm(s: &str) -> Result<f64, String> {
    let trimmed = s.trim();
    if let Some(num) = trimmed.strip_suffix("mm") {
        num.trim()
            .parse::<f64>()
            .map_err(|_| format!("Invalid length value '{}'", s))
    } else if let Some(num) = trimmed.strip_suffix("mil") {
        num.trim()
            .parse::<f64>()
            .map(|m| ((m * 0.0254) * 10000.0).round() / 10000.0)
            .map_err(|_| format!("Invalid length value '{}'", s))
    } else {
        trimmed
            .parse::<f64>()
            .map_err(|_| format!("Invalid length value '{}' (expected mm or mil)", s))
    }
}

fn preset_rules(name: &str) -> Result<ResolvedBoardRules, String> {
    match name {
        "jlcpcb-2layer" => Ok(ResolvedBoardRules {
            default_clearance: Some(0.127),
            default_track_width: Some(0.15),
            default_via_diameter: Some(0.6),
            default_via_drill: Some(0.3),
            min_clearance: Some(0.127),
            min_track_width: Some(0.127),
            min_via_diameter: Some(0.45),
            min_via_drill: Some(0.2),
            min_hole_to_hole: Some(0.25),
            min_copper_edge_clearance: Some(0.3),
        }),
        "jlcpcb-4layer" => Ok(ResolvedBoardRules {
            default_clearance: Some(0.1),
            default_track_width: Some(0.127),
            default_via_diameter: Some(0.45),
            default_via_drill: Some(0.2),
            min_clearance: Some(0.09),
            min_track_width: Some(0.09),
            min_via_diameter: Some(0.4),
            min_via_drill: Some(0.2),
            min_hole_to_hole: Some(0.25),
            min_copper_edge_clearance: Some(0.3),
        }),
        "oshpark-2layer" => Ok(ResolvedBoardRules {
            default_clearance: Some(0.1524),
            default_track_width: Some(0.1524),
            default_via_diameter: Some(0.6858),
            default_via_drill: Some(0.254),
            min_clearance: Some(0.1524),
            min_track_width: Some(0.1524),
            min_via_diameter: Some(0.6858),
            min_via_drill: Some(0.254),
            min_hole_to_hole: Some(0.254),
            min_copper_edge_clearance: Some(0.381),
        }),
        "oshpark-4layer" => Ok(ResolvedBoardRules {
            default_clearance: Some(0.127),
            default_track_width: Some(0.127),
            default_via_diameter: Some(0.4572),
            default_via_drill: Some(0.254),
            min_clearance: Some(0.127),
            min_track_width: Some(0.127),
            min_via_diameter: Some(0.4572),
            min_via_drill: Some(0.254),
            min_hole_to_hole: Some(0.254),
            min_copper_edge_clearance: Some(0.381),
        }),
        _ => Err(format!(
            "Unknown rules preset '{}' (supported: jlcpcb-2layer, jlcpcb-4layer, oshpark-2layer, oshpark-4layer)",
            name
        )),
    }
}

fn resolve_board_rules(section: &RulesSection) -> Result<ResolvedBoardRules, String> {
    let mut resolved = if let Some(preset) = &section.preset {
        preset_rules(preset)?
    } else {
        ResolvedBoardRules::default()
    };

    if let Some(def) = &section.default {
        if let Some(v) = &def.clearance {
            resolved.default_clearance = Some(parse_length_mm(v)?);
        }
        if let Some(v) = &def.track_width {
            resolved.default_track_width = Some(parse_length_mm(v)?);
        }
        if let Some(v) = &def.via_diameter {
            resolved.default_via_diameter = Some(parse_length_mm(v)?);
        }
        if let Some(v) = &def.via_drill {
            resolved.default_via_drill = Some(parse_length_mm(v)?);
        }
    }

    if let Some(v) = &section.min_clearance {
        resolved.min_clearance = Some(parse_length_mm(v)?);
    }
    if let Some(v) = &section.min_track_width {
        resolved.min_track_width = Some(parse_length_mm(v)?);
    }
    if let Some(v) = &section.min_via_diameter {
        resolved.min_via_diameter = Some(parse_length_mm(v)?);
    }
    if let Some(v) = &section.min_via_drill {
        resolved.min_via_drill = Some(parse_length_mm(v)?);
    }
    if let Some(v) = &section.min_hole_to_hole {
        resolved.min_hole_to_hole = Some(parse_length_mm(v)?);
    }
    if let Some(v) = &section.min_copper_edge_clearance {
        resolved.min_copper_edge_clearance = Some(parse_length_mm(v)?);
    }

    Ok(resolved)
}

pub fn generate_kicad_dru(ir: &FlatNetlistIR) -> String {
    let mut out = String::new();
    out.push_str("(version 1)\n\n");

    for net in &ir.nets {
        if let Some(w) = &net.width {
            let rule_name = format!("width_{}", net.name);
            out.push_str(&format!("(rule \"{}\"\n", rule_name));
            out.push_str(&format!("  (constraint track_width (min {}))\n", w));
            out.push_str(&format!("  (condition \"Matchnet('{}')\")\n", net.name));
            out.push_str(")\n\n");
        }
    }

    out
}

pub fn merge_kicad_pro(ir: &FlatNetlistIR, existing_json: Option<&str>) -> Result<String, String> {
    merge_kicad_pro_with_rules(ir, existing_json, None)
}

pub fn merge_kicad_pro_with_rules(
    ir: &FlatNetlistIR,
    existing_json: Option<&str>,
    rules_section: Option<&RulesSection>,
) -> Result<String, String> {
    let empty = BTreeMap::new();
    merge_kicad_pro_with_config(ir, existing_json, rules_section, &empty)
}

pub fn merge_kicad_pro_with_config(
    ir: &FlatNetlistIR,
    existing_json: Option<&str>,
    rules_section: Option<&RulesSection>,
    netclasses: &BTreeMap<String, NetclassConfig>,
) -> Result<String, String> {
    let resolved_rules = match rules_section {
        Some(sec) => Some(resolve_board_rules(sec)?),
        None => None,
    };

    let mut root: serde_json::Value = if let Some(content) = existing_json {
        serde_json::from_str(content).map_err(|e| e.to_string())?
    } else {
        json!({
            "meta": {
                "filename": format!("{}.kicad_pro", ir.top_module),
                "version": 1
            }
        })
    };

    if !root.is_object() {
        root = json!({});
    }

    let root_obj = root.as_object_mut().unwrap();

    // 0. Board-level design_settings.rules (from [rules] in kinema.toml)
    if let Some(ref rules) = resolved_rules {
        let has_board_rules = rules.min_clearance.is_some()
            || rules.min_track_width.is_some()
            || rules.min_via_diameter.is_some()
            || rules.min_via_drill.is_some()
            || rules.min_hole_to_hole.is_some()
            || rules.min_copper_edge_clearance.is_some();

        if has_board_rules {
            let board_val = root_obj.entry("board").or_insert_with(|| json!({}));
            if !board_val.is_object() {
                *board_val = json!({});
            }
            let ds_val = board_val
                .as_object_mut()
                .unwrap()
                .entry("design_settings")
                .or_insert_with(|| json!({}));
            if !ds_val.is_object() {
                *ds_val = json!({});
            }
            let rules_val = ds_val
                .as_object_mut()
                .unwrap()
                .entry("rules")
                .or_insert_with(|| json!({}));
            if !rules_val.is_object() {
                *rules_val = json!({});
            }
            let rules_obj = rules_val.as_object_mut().unwrap();

            if let Some(v) = rules.min_clearance {
                rules_obj.insert("min_clearance".into(), json!(v));
            }
            if let Some(v) = rules.min_track_width {
                rules_obj.insert("min_track_width".into(), json!(v));
            }
            if let Some(v) = rules.min_via_diameter {
                rules_obj.insert("min_via_diameter".into(), json!(v));
            }
            if let Some(v) = rules.min_via_drill {
                rules_obj.insert("min_through_hole_diameter".into(), json!(v));
            }
            if let Some(v) = rules.min_hole_to_hole {
                rules_obj.insert("min_hole_to_hole".into(), json!(v));
            }
            if let Some(v) = rules.min_copper_edge_clearance {
                rules_obj.insert("min_copper_edge_clearance".into(), json!(v));
            }
        }
    }

    let net_settings = root_obj.entry("net_settings").or_insert_with(|| json!({}));
    if !net_settings.is_object() {
        *net_settings = json!({});
    }

    // 1. Classes
    let mut classes_vec: Vec<serde_json::Value> = net_settings
        .get("classes")
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_else(|| {
            vec![json!({
                "name": "Default",
                "clearance": 0.2,
                "track_width": 0.25
            })]
        });

    let mut class_map: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (i, c) in classes_vec.iter().enumerate() {
        if let Some(name) = c.get("name").and_then(|n| n.as_str()) {
            class_map.insert(name.to_string(), i);
        }
    }

    // Apply [rules].default to the Default netclass (preserving any other KiCad fields)
    if let Some(ref rules) = resolved_rules {
        let has_default_overrides = rules.default_clearance.is_some()
            || rules.default_track_width.is_some()
            || rules.default_via_diameter.is_some()
            || rules.default_via_drill.is_some();
        if has_default_overrides {
            let idx = if let Some(&i) = class_map.get("Default") {
                i
            } else {
                let i = classes_vec.len();
                class_map.insert("Default".to_string(), i);
                classes_vec.push(json!({
                    "name": "Default",
                    "clearance": 0.2,
                    "track_width": 0.25
                }));
                i
            };
            if let Some(obj) = classes_vec[idx].as_object_mut() {
                if let Some(v) = rules.default_clearance {
                    obj.insert("clearance".into(), json!(v));
                }
                if let Some(v) = rules.default_track_width {
                    obj.insert("track_width".into(), json!(v));
                }
                if let Some(v) = rules.default_via_diameter {
                    obj.insert("via_diameter".into(), json!(v));
                }
                if let Some(v) = rules.default_via_drill {
                    obj.insert("via_drill".into(), json!(v));
                }
            }
        }
    }

    let fallback_clearance = resolved_rules
        .as_ref()
        .and_then(|r| r.default_clearance)
        .unwrap_or(0.25);

    // Apply explicit [netclass.<Name>] definitions from kinema.toml
    for (nc_name, nc_cfg) in netclasses {
        let idx = if let Some(&i) = class_map.get(nc_name) {
            i
        } else {
            let i = classes_vec.len();
            class_map.insert(nc_name.clone(), i);
            classes_vec.push(json!({
                "name": nc_name,
                "clearance": fallback_clearance,
                "track_width": 0.25
            }));
            i
        };
        if let Some(obj) = classes_vec[idx].as_object_mut() {
            obj.insert("name".into(), json!(nc_name));
            if let Some(v) = &nc_cfg.clearance {
                obj.insert("clearance".into(), json!(parse_length_mm(v)?));
            }
            if let Some(v) = &nc_cfg.track_width {
                obj.insert("track_width".into(), json!(parse_length_mm(v)?));
            }
            if let Some(v) = &nc_cfg.via_diameter {
                obj.insert("via_diameter".into(), json!(parse_length_mm(v)?));
            }
            if let Some(v) = &nc_cfg.via_drill {
                obj.insert("via_drill".into(), json!(parse_length_mm(v)?));
            }
            if let Some(v) = &nc_cfg.diff_pair_width {
                obj.insert("diff_pair_width".into(), json!(parse_length_mm(v)?));
            }
            if let Some(v) = &nc_cfg.diff_pair_gap {
                obj.insert("diff_pair_gap".into(), json!(parse_length_mm(v)?));
            }
        }
    }

    for net in &ir.nets {
        if let Some(nc) = &net.netclass {
            let cfg_has_track_width = netclasses
                .get(nc)
                .is_some_and(|c| c.track_width.is_some());
            let wire_width = net.width.as_ref().and_then(|w| parse_length_mm(w).ok());

            if let Some(&idx) = class_map.get(nc) {
                if let Some(obj) = classes_vec[idx].as_object_mut() {
                    obj.insert("name".into(), json!(nc));
                    obj.entry("clearance")
                        .or_insert_with(|| json!(fallback_clearance));
                    if !cfg_has_track_width {
                        if let Some(w) = wire_width {
                            obj.insert("track_width".into(), json!(w));
                        } else {
                            obj.entry("track_width").or_insert_with(|| json!(0.5));
                        }
                    }
                }
            } else {
                let new_class = json!({
                    "name": nc,
                    "clearance": fallback_clearance,
                    "track_width": wire_width.unwrap_or(0.5)
                });
                class_map.insert(nc.clone(), classes_vec.len());
                classes_vec.push(new_class);
            }
        }
    }
    net_settings["classes"] = serde_json::Value::Array(classes_vec);

    // 2. Netclass patterns
    let mut patterns_vec: Vec<serde_json::Value> = net_settings
        .get("netclass_patterns")
        .and_then(|p| p.as_array())
        .cloned()
        .unwrap_or_default();

    let mut pattern_map: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (i, p) in patterns_vec.iter().enumerate() {
        if let Some(pat) = p.get("pattern").and_then(|pt| pt.as_str()) {
            pattern_map.insert(pat.to_string(), i);
        }
    }

    for net in &ir.nets {
        if let Some(nc) = &net.netclass {
            let entry = json!({
                "netclass": nc,
                "pattern": net.name
            });
            if let Some(&idx) = pattern_map.get(&net.name) {
                patterns_vec[idx] = entry;
            } else {
                pattern_map.insert(net.name.clone(), patterns_vec.len());
                patterns_vec.push(entry);
            }
        }
    }
    net_settings["netclass_patterns"] = serde_json::Value::Array(patterns_vec);

    serde_json::to_string_pretty(&root).map_err(|e| e.to_string())
}

pub fn generate_kicad_pro(ir: &FlatNetlistIR) -> String {
    merge_kicad_pro(ir, None).unwrap_or_default()
}
