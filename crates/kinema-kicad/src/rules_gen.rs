use kinema_elab::ir::{DiffPair, FlatNetlistIR};
use kinema_syntax::project::{NetclassConfig, RulesSection};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleValidationError {
    pub rule_kind: String, // "length", "skew", "diffpair"
    pub rule_name: String,
    pub message: String,
}

impl std::fmt::Display for RuleValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "rules.{}.{}: {}", self.rule_kind, self.rule_name, self.message)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedLengthRule {
    pub name: String,
    pub netclass: Option<String>,
    pub explicit_nets: Vec<String>,
    pub exclude_nets: Vec<String>,
    pub selected_nets: Vec<String>,
    pub min_str: Option<String>,
    pub min_mm: Option<f64>,
    pub max_str: Option<String>,
    pub max_mm: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSkewRule {
    pub name: String,
    pub selected_nets: Vec<String>,
    pub max_str: String,
    pub max_mm: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedDiffPairRule {
    pub name: String,
    pub pairs: Vec<DiffPair>,
    pub min_width_str: Option<String>,
    pub min_width_mm: Option<f64>,
    pub max_width_str: Option<String>,
    pub max_width_mm: Option<f64>,
    pub min_gap_str: Option<String>,
    pub min_gap_mm: Option<f64>,
    pub max_gap_str: Option<String>,
    pub max_gap_mm: Option<f64>,
    pub max_skew_str: Option<String>,
    pub max_skew_mm: Option<f64>,
    pub pad_escape_mm: f64,
    pub max_uncoupled_mm: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolvedPhysicalRules {
    pub length: Vec<ResolvedLengthRule>,
    pub skew: Vec<ResolvedSkewRule>,
    pub diffpair: Vec<ResolvedDiffPairRule>,
}

/// Strictly parse a physical length with explicit unit (`mm` or `mil`).
pub fn parse_strict_length_mm(s: &str, allow_zero: bool) -> Result<f64, String> {
    let trimmed = s.trim();
    let mm = if let Some(num) = trimmed.strip_suffix("mm") {
        num.trim()
            .parse::<f64>()
            .map_err(|_| format!("Invalid length value '{}' (expected number with 'mm' or 'mil' unit)", s))?
    } else if let Some(num) = trimmed.strip_suffix("mil") {
        let m = num
            .trim()
            .parse::<f64>()
            .map_err(|_| format!("Invalid length value '{}' (expected number with 'mm' or 'mil' unit)", s))?;
        ((m * 0.0254) * 10000.0).round() / 10000.0
    } else {
        return Err(format!(
            "Length value '{}' must include explicit unit 'mm' or 'mil'",
            s
        ));
    };

    if !mm.is_finite() {
        return Err(format!("Length value '{}' must be a finite number", s));
    }
    if allow_zero {
        if mm < 0.0 {
            return Err(format!("Length value '{}' must be non-negative", s));
        }
    } else if mm <= 0.0 {
        return Err(format!("Length value '{}' must be greater than zero", s));
    }
    Ok(mm)
}

pub fn resolve_physical_rules(
    ir: &FlatNetlistIR,
    rules_section: Option<&RulesSection>,
) -> Result<ResolvedPhysicalRules, Vec<RuleValidationError>> {
    let Some(section) = rules_section else {
        return Ok(ResolvedPhysicalRules::default());
    };

    let all_net_names: HashSet<&str> = ir.nets.iter().map(|n| n.name.as_str()).collect();
    let mut nets_by_class: HashMap<&str, Vec<&str>> = HashMap::new();
    for net in &ir.nets {
        if let Some(nc) = &net.netclass {
            nets_by_class.entry(nc.as_str()).or_default().push(net.name.as_str());
        }
    }

    let mut errors = Vec::new();
    let mut resolved = ResolvedPhysicalRules::default();

    // 1. Resolve [rules.length.*]
    for (rule_name, cfg) in &section.length {
        let mut rule_ok = true;

        let min_mm = match &cfg.min {
            Some(s) => match parse_strict_length_mm(s, false) {
                Ok(v) => Some(v),
                Err(e) => {
                    errors.push(RuleValidationError {
                        rule_kind: "length".into(),
                        rule_name: rule_name.clone(),
                        message: format!("invalid min: {}", e),
                    });
                    rule_ok = false;
                    None
                }
            },
            None => None,
        };
        let max_mm = match &cfg.max {
            Some(s) => match parse_strict_length_mm(s, false) {
                Ok(v) => Some(v),
                Err(e) => {
                    errors.push(RuleValidationError {
                        rule_kind: "length".into(),
                        rule_name: rule_name.clone(),
                        message: format!("invalid max: {}", e),
                    });
                    rule_ok = false;
                    None
                }
            },
            None => None,
        };

        if cfg.min.is_none() && cfg.max.is_none() {
            errors.push(RuleValidationError {
                rule_kind: "length".into(),
                rule_name: rule_name.clone(),
                message: "must specify at least one of 'min' or 'max'".into(),
            });
            rule_ok = false;
        }
        if let (Some(lo), Some(hi)) = (min_mm, max_mm) {
            if lo > hi {
                errors.push(RuleValidationError {
                    rule_kind: "length".into(),
                    rule_name: rule_name.clone(),
                    message: format!("min ({}mm) cannot exceed max ({}mm)", lo, hi),
                });
                rule_ok = false;
            }
        }

        if cfg.netclass.is_none() && cfg.nets.is_empty() {
            errors.push(RuleValidationError {
                rule_kind: "length".into(),
                rule_name: rule_name.clone(),
                message: "selector must specify 'netclass' and/or 'nets'".into(),
            });
            rule_ok = false;
        }

        let mut selected = BTreeSet::new();
        if let Some(nc) = &cfg.netclass {
            match nets_by_class.get(nc.as_str()) {
                Some(members) if !members.is_empty() => {
                    for &m in members {
                        selected.insert(m.to_string());
                    }
                }
                _ => {
                    errors.push(RuleValidationError {
                        rule_kind: "length".into(),
                        rule_name: rule_name.clone(),
                        message: format!("netclass '{}' matched no nets in elaborated design", nc),
                    });
                    rule_ok = false;
                }
            }
        }

        let mut explicit_nets = BTreeSet::new();
        for n in &cfg.nets {
            if !all_net_names.contains(n.as_str()) {
                errors.push(RuleValidationError {
                    rule_kind: "length".into(),
                    rule_name: rule_name.clone(),
                    message: format!("selected net '{}' not found in elaborated design", n),
                });
                rule_ok = false;
            } else {
                selected.insert(n.clone());
                explicit_nets.insert(n.clone());
            }
        }

        let mut exclude_nets = BTreeSet::new();
        for ex in &cfg.exclude {
            if !all_net_names.contains(ex.as_str()) {
                errors.push(RuleValidationError {
                    rule_kind: "length".into(),
                    rule_name: rule_name.clone(),
                    message: format!("excluded net '{}' not found in elaborated design", ex),
                });
                rule_ok = false;
            } else {
                selected.remove(ex);
                exclude_nets.insert(ex.clone());
            }
        }

        if rule_ok && selected.is_empty() {
            errors.push(RuleValidationError {
                rule_kind: "length".into(),
                rule_name: rule_name.clone(),
                message: "selector matched no nets after exclusions".into(),
            });
            rule_ok = false;
        }

        if rule_ok {
            resolved.length.push(ResolvedLengthRule {
                name: rule_name.clone(),
                netclass: cfg.netclass.clone(),
                explicit_nets: explicit_nets.into_iter().collect(),
                exclude_nets: exclude_nets.into_iter().collect(),
                selected_nets: selected.into_iter().collect(),
                min_str: cfg.min.as_ref().map(|s| s.trim().to_string()),
                min_mm,
                max_str: cfg.max.as_ref().map(|s| s.trim().to_string()),
                max_mm,
            });
        }
    }

    // 2. Resolve [rules.skew.*]
    for (rule_name, cfg) in &section.skew {
        let mut rule_ok = true;

        let max_mm = match parse_strict_length_mm(&cfg.max, false) {
            Ok(v) => v,
            Err(e) => {
                errors.push(RuleValidationError {
                    rule_kind: "skew".into(),
                    rule_name: rule_name.clone(),
                    message: format!("invalid max: {}", e),
                });
                rule_ok = false;
                0.0
            }
        };

        if cfg.netclass.is_none() && cfg.nets.is_empty() {
            errors.push(RuleValidationError {
                rule_kind: "skew".into(),
                rule_name: rule_name.clone(),
                message: "must specify 'nets' and/or 'netclass'".into(),
            });
            rule_ok = false;
        }

        let mut selected = BTreeSet::new();
        if let Some(nc) = &cfg.netclass {
            match nets_by_class.get(nc.as_str()) {
                Some(members) if !members.is_empty() => {
                    for &m in members {
                        selected.insert(m.to_string());
                    }
                }
                _ => {
                    errors.push(RuleValidationError {
                        rule_kind: "skew".into(),
                        rule_name: rule_name.clone(),
                        message: format!("netclass '{}' matched no nets in elaborated design", nc),
                    });
                    rule_ok = false;
                }
            }
        }

        for n in &cfg.nets {
            if !all_net_names.contains(n.as_str()) {
                errors.push(RuleValidationError {
                    rule_kind: "skew".into(),
                    rule_name: rule_name.clone(),
                    message: format!("member net '{}' not found in elaborated design", n),
                });
                rule_ok = false;
            } else {
                selected.insert(n.clone());
            }
        }

        for ex in &cfg.exclude {
            if !all_net_names.contains(ex.as_str()) {
                errors.push(RuleValidationError {
                    rule_kind: "skew".into(),
                    rule_name: rule_name.clone(),
                    message: format!("excluded net '{}' not found in elaborated design", ex),
                });
                rule_ok = false;
            } else {
                selected.remove(ex);
            }
        }

        if rule_ok && selected.len() < 2 {
            errors.push(RuleValidationError {
                rule_kind: "skew".into(),
                rule_name: rule_name.clone(),
                message: format!(
                    "matched group must resolve to at least 2 distinct nets (found {})",
                    selected.len()
                ),
            });
            rule_ok = false;
        }

        if rule_ok {
            resolved.skew.push(ResolvedSkewRule {
                name: rule_name.clone(),
                selected_nets: selected.into_iter().collect(),
                max_str: cfg.max.trim().to_string(),
                max_mm,
            });
        }
    }

    // 3. Resolve [rules.diffpair.*]
    for (rule_name, cfg) in &section.diffpair {
        let mut rule_ok = true;
        let mut requested_pairs = Vec::new();
        if let Some(p) = &cfg.pair {
            requested_pairs.push(p.clone());
        }
        for p in &cfg.pairs {
            if !requested_pairs.contains(p) {
                requested_pairs.push(p.clone());
            }
        }
        if requested_pairs.is_empty() {
            errors.push(RuleValidationError {
                rule_kind: "diffpair".into(),
                rule_name: rule_name.clone(),
                message: "must specify 'pair' or 'pairs'".into(),
            });
            rule_ok = false;
        }

        let diffpair_scoped_name = |dp: &DiffPair| -> String {
            if dp.name.contains('.') {
                dp.name.clone()
            } else if let Some((scope, _)) = dp.positive_net.rsplit_once('.') {
                format!("{}.{}", scope, dp.name)
            } else {
                dp.name.clone()
            }
        };

        let mut resolved_pairs = Vec::new();
        for req in &requested_pairs {
            let exact: Vec<&DiffPair> = ir
                .diffpairs
                .iter()
                .filter(|d| d.name == *req || diffpair_scoped_name(d) == *req)
                .collect();
            if exact.len() == 1 {
                resolved_pairs.push(exact[0].clone());
            } else if exact.len() > 1 {
                errors.push(RuleValidationError {
                    rule_kind: "diffpair".into(),
                    rule_name: rule_name.clone(),
                    message: format!(
                        "differential pair '{}' is ambiguous across hierarchical scopes; use full scoped name",
                        req
                    ),
                });
                rule_ok = false;
            } else {
                let suffix = format!(".{}", req);
                let suffix_match: Vec<&DiffPair> = ir
                    .diffpairs
                    .iter()
                    .filter(|d| {
                        d.name.ends_with(&suffix) || diffpair_scoped_name(d).ends_with(&suffix)
                    })
                    .collect();
                if suffix_match.len() == 1 {
                    resolved_pairs.push(suffix_match[0].clone());
                } else if suffix_match.len() > 1 {
                    errors.push(RuleValidationError {
                        rule_kind: "diffpair".into(),
                        rule_name: rule_name.clone(),
                        message: format!(
                            "differential pair '{}' is ambiguous across hierarchical scopes; use full scoped name",
                            req
                        ),
                    });
                    rule_ok = false;
                } else {
                    errors.push(RuleValidationError {
                        rule_kind: "diffpair".into(),
                        rule_name: rule_name.clone(),
                        message: format!(
                            "differential pair '{}' not found in elaborated design",
                            req
                        ),
                    });
                    rule_ok = false;
                }
            }
        }

        let mut parse_opt = |field: &str, opt: &Option<String>, allow_zero: bool| -> Option<f64> {
            match opt {
                Some(s) => match parse_strict_length_mm(s, allow_zero) {
                    Ok(v) => Some(v),
                    Err(e) => {
                        errors.push(RuleValidationError {
                            rule_kind: "diffpair".into(),
                            rule_name: rule_name.clone(),
                            message: format!("invalid {}: {}", field, e),
                        });
                        rule_ok = false;
                        None
                    }
                },
                None => None,
            }
        };

        let min_width_mm = parse_opt("min_width", &cfg.min_width, false);
        let max_width_mm = parse_opt("max_width", &cfg.max_width, false);
        let min_gap_mm = parse_opt("min_gap", &cfg.min_gap, false);
        let max_gap_mm = parse_opt("max_gap", &cfg.max_gap, false);
        let max_skew_mm = parse_opt("max_skew", &cfg.max_skew, false);
        let pad_escape_mm = parse_opt("pad_escape", &cfg.pad_escape, true).unwrap_or(0.0);
        let max_uncoupled_mm = parse_opt("max_uncoupled", &cfg.max_uncoupled, true).unwrap_or(0.0);

        if cfg.min_width.is_none()
            && cfg.max_width.is_none()
            && cfg.min_gap.is_none()
            && cfg.max_gap.is_none()
            && cfg.max_skew.is_none()
        {
            errors.push(RuleValidationError {
                rule_kind: "diffpair".into(),
                rule_name: rule_name.clone(),
                message: "must specify at least one of 'min_width', 'max_width', 'min_gap', 'max_gap', or 'max_skew'".into(),
            });
            rule_ok = false;
        }
        if let (Some(lo), Some(hi)) = (min_width_mm, max_width_mm) {
            if lo > hi {
                errors.push(RuleValidationError {
                    rule_kind: "diffpair".into(),
                    rule_name: rule_name.clone(),
                    message: format!("min_width ({}mm) cannot exceed max_width ({}mm)", lo, hi),
                });
                rule_ok = false;
            }
        }
        if let (Some(lo), Some(hi)) = (min_gap_mm, max_gap_mm) {
            if lo > hi {
                errors.push(RuleValidationError {
                    rule_kind: "diffpair".into(),
                    rule_name: rule_name.clone(),
                    message: format!("min_gap ({}mm) cannot exceed max_gap ({}mm)", lo, hi),
                });
                rule_ok = false;
            }
        }

        if rule_ok {
            resolved.diffpair.push(ResolvedDiffPairRule {
                name: rule_name.clone(),
                pairs: resolved_pairs,
                min_width_str: cfg.min_width.as_ref().map(|s| s.trim().to_string()),
                min_width_mm,
                max_width_str: cfg.max_width.as_ref().map(|s| s.trim().to_string()),
                max_width_mm,
                min_gap_str: cfg.min_gap.as_ref().map(|s| s.trim().to_string()),
                min_gap_mm,
                max_gap_str: cfg.max_gap.as_ref().map(|s| s.trim().to_string()),
                max_gap_mm,
                max_skew_str: cfg.max_skew.as_ref().map(|s| s.trim().to_string()),
                max_skew_mm,
                pad_escape_mm,
                max_uncoupled_mm,
            });
        }
    }

    if errors.is_empty() {
        Ok(resolved)
    } else {
        Err(errors)
    }
}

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

fn escape_dru_single_quoted(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

fn format_length_condition(rule: &ResolvedLengthRule) -> String {
    let mut include_clauses = Vec::new();
    if let Some(nc) = &rule.netclass {
        include_clauses.push(format!("A.NetClass == '{}'", escape_dru_single_quoted(nc)));
    }
    if rule.netclass.is_none() {
        for n in &rule.selected_nets {
            include_clauses.push(format!("A.NetName == '{}'", escape_dru_single_quoted(n)));
        }
    } else {
        for n in &rule.explicit_nets {
            include_clauses.push(format!("A.NetName == '{}'", escape_dru_single_quoted(n)));
        }
    }

    let include_expr = if include_clauses.len() > 1 && !rule.exclude_nets.is_empty() {
        format!("({})", include_clauses.join(" || "))
    } else {
        include_clauses.join(" || ")
    };

    if rule.netclass.is_none() || rule.exclude_nets.is_empty() {
        include_expr
    } else {
        let mut parts = vec![include_expr];
        for ex in &rule.exclude_nets {
            parts.push(format!("A.NetName != '{}'", escape_dru_single_quoted(ex)));
        }
        parts.join(" && ")
    }
}

fn format_bounds(min: Option<&str>, max: Option<&str>) -> String {
    let mut parts = Vec::new();
    if let Some(lo) = min {
        parts.push(format!("(min {})", lo));
    }
    if let Some(hi) = max {
        parts.push(format!("(max {})", hi));
    }
    parts.join(" ")
}

pub fn generate_kicad_dru(ir: &FlatNetlistIR) -> String {
    generate_kicad_dru_with_rules(ir, None).unwrap_or_default()
}

pub fn generate_kicad_dru_with_rules(
    ir: &FlatNetlistIR,
    rules_section: Option<&RulesSection>,
) -> Result<String, Vec<RuleValidationError>> {
    let resolved = resolve_physical_rules(ir, rules_section)?;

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

    for rule in &resolved.length {
        let cond = format_length_condition(rule);
        let bounds = format_bounds(rule.min_str.as_deref(), rule.max_str.as_deref());
        out.push_str(&format!("(rule \"{}\"\n", rule.name));
        out.push_str(&format!("  (condition \"{}\")\n", cond));
        out.push_str(&format!("  (constraint length {})\n", bounds));
        out.push_str(")\n\n");
    }

    for rule in &resolved.skew {
        let cond = rule
            .selected_nets
            .iter()
            .map(|n| format!("A.NetName == '{}'", escape_dru_single_quoted(n)))
            .collect::<Vec<_>>()
            .join(" || ");
        out.push_str(&format!("(rule \"{}\"\n", rule.name));
        out.push_str(&format!("  (condition \"{}\")\n", cond));
        out.push_str(&format!("  (constraint skew (max {}))\n", rule.max_str));
        out.push_str(")\n\n");
    }

    for rule in &resolved.diffpair {
        for dp in &rule.pairs {
            let mut constraints = Vec::new();

            // KiCad DRC applies track_width uniformly without pad_escape exemptions, so omit
            // track_width from .kicad_dru when pad_escape > 0 (enforced by Kinema equiv instead).
            if rule.pad_escape_mm == 0.0
                && (rule.min_width_str.is_some() || rule.max_width_str.is_some())
            {
                let bounds = format_bounds(
                    rule.min_width_str.as_deref(),
                    rule.max_width_str.as_deref(),
                );
                constraints.push(format!("  (constraint track_width {})", bounds));
            }

            // KiCad DRC does not apply pad_escape or max_uncoupled exemptions to diff_pair_gap
            // (max ...), so omit (max ...) from .kicad_dru when either tolerance is enabled
            // while retaining (min ...) in .kicad_dru and enforcing max_gap in Kinema equiv.
            let dru_min_gap = rule.min_gap_str.as_deref();
            let dru_max_gap = if rule.pad_escape_mm > 0.0 || rule.max_uncoupled_mm > 0.0 {
                None
            } else {
                rule.max_gap_str.as_deref()
            };
            if dru_min_gap.is_some() || dru_max_gap.is_some() {
                let bounds = format_bounds(dru_min_gap, dru_max_gap);
                constraints.push(format!("  (constraint diff_pair_gap {})", bounds));
            }

            if let Some(skew) = &rule.max_skew_str {
                constraints.push(format!("  (constraint skew (max {}))", skew));
            }

            if constraints.is_empty() {
                continue;
            }

            let dru_name = if rule.pairs.len() == 1 {
                format!("diffpair_{}", rule.name)
            } else {
                format!("diffpair_{}_{}", rule.name, dp.name)
            };
            let cond = format!(
                "A.NetName == '{}' || A.NetName == '{}'",
                escape_dru_single_quoted(&dp.positive_net),
                escape_dru_single_quoted(&dp.negative_net),
            );
            out.push_str(&format!("(rule \"{}\"\n", dru_name));
            out.push_str(&format!("  (condition \"{}\")\n", cond));
            for line in constraints {
                out.push_str(&line);
                out.push('\n');
            }
            out.push_str(")\n\n");
        }
    }

    Ok(out)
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
