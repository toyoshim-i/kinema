//! Headless KiCad PCB board synchronization from Kinema FlatNetlistIR (#17).

use crate::footprint::FootprintResolver;
use crate::pcb_parser::transform_kicad_point;
use crate::sexpr::{format_sexpr, parse_sexpr, SExpr};
use kinema_elab::ir::{FlatComponent, FlatNetlistIR};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const PAD_TOUCH_TOLERANCE_MM: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NetStyle {
    Numbered,       // Top-level (net 1 "VCC") + pad (net 1 "VCC")
    NamedWithTable, // Top-level (net "VCC") + pad (net "VCC")
    InlineNamed,    // KiCad 10: no top-level (net ...) table; inline (net "VCC") on pads & copper
}

impl NetStyle {
    fn is_named(self) -> bool {
        matches!(self, Self::NamedWithTable | Self::InlineNamed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncComponentChange {
    pub refdes: String,
    pub path: String,
    pub uuid: String,
    pub footprint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_footprint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_refdes: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaleConnection {
    pub reason: String,
    pub item_kind: String, // "segment", "arc", "via", "zone"
    pub net: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pad: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y_mm: Option<f64>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncErrorItem {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footprint: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncPlan {
    pub board_path: String,
    pub dry_run: bool,
    pub created_board: bool,
    pub changed: bool,
    pub written: bool,
    pub added: Vec<SyncComponentChange>,
    pub replaced: Vec<SyncComponentChange>,
    pub updated: Vec<SyncComponentChange>,
    pub removed: Vec<SyncComponentChange>,
    pub nets_added: Vec<String>,
    pub nets_removed: Vec<String>,
    pub stale_connections: Vec<StaleConnection>,
    pub errors: Vec<SyncErrorItem>,
}

impl SyncPlan {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct SyncOutput {
    pub plan: SyncPlan,
    /// Updated `.kicad_pcb` text when `plan.ok() && plan.changed` (None on errors or no-op).
    pub board_content: Option<String>,
}

#[derive(Debug, Clone)]
struct ExistingFpInfo {
    footprint: String,
    refdes: String,
    uuid_key: String, // from tstamp or path
    board_only: bool,
    layer: String,
    x: f64,
    y: f64,
    rot: f64,
    pads: Vec<(String, String, f64, f64)>, // (pad_num, net_name, gx, gy)
}

#[derive(Debug, Clone)]
struct CopperItem {
    kind: &'static str,
    net_code: usize,
    net_name: String,
    layer: Option<String>,
    points: Vec<(f64, f64)>,
}

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

fn fmt_num(v: f64) -> String {
    let r = round4(v);
    if (r - r.round()).abs() < 1e-6 {
        format!("{}", r.round() as i64)
    } else {
        let s = format!("{:.4}", r);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn new_board_skeleton() -> SExpr {
    SExpr::list(vec![
        SExpr::atom("kicad_pcb"),
        SExpr::list(vec![SExpr::atom("version"), SExpr::atom("20241229")]),
        SExpr::list(vec![SExpr::atom("generator"), SExpr::str("kinema")]),
        SExpr::list(vec![
            SExpr::atom("generator_version"),
            SExpr::str(env!("CARGO_PKG_VERSION")),
        ]),
        SExpr::list(vec![
            SExpr::atom("general"),
            SExpr::list(vec![SExpr::atom("thickness"), SExpr::atom("1.6")]),
        ]),
        SExpr::list(vec![SExpr::atom("paper"), SExpr::str("A4")]),
        SExpr::list(vec![
            SExpr::atom("layers"),
            SExpr::list(vec![SExpr::atom("0"), SExpr::str("F.Cu"), SExpr::atom("signal")]),
            SExpr::list(vec![SExpr::atom("31"), SExpr::str("B.Cu"), SExpr::atom("signal")]),
            SExpr::list(vec![SExpr::atom("36"), SExpr::str("B.SilkS"), SExpr::atom("user")]),
            SExpr::list(vec![SExpr::atom("37"), SExpr::str("F.SilkS"), SExpr::atom("user")]),
            SExpr::list(vec![SExpr::atom("38"), SExpr::str("B.Mask"), SExpr::atom("user")]),
            SExpr::list(vec![SExpr::atom("39"), SExpr::str("F.Mask"), SExpr::atom("user")]),
            SExpr::list(vec![SExpr::atom("44"), SExpr::str("Edge.Cuts"), SExpr::atom("user")]),
            SExpr::list(vec![SExpr::atom("46"), SExpr::str("B.CrtYd"), SExpr::atom("user")]),
            SExpr::list(vec![SExpr::atom("47"), SExpr::str("F.CrtYd"), SExpr::atom("user")]),
            SExpr::list(vec![SExpr::atom("48"), SExpr::str("B.Fab"), SExpr::atom("user")]),
            SExpr::list(vec![SExpr::atom("49"), SExpr::str("F.Fab"), SExpr::atom("user")]),
        ]),
        SExpr::list(vec![
            SExpr::atom("setup"),
            SExpr::list(vec![SExpr::atom("pad_to_mask_clearance"), SExpr::atom("0")]),
        ]),
        SExpr::list(vec![SExpr::atom("net"), SExpr::atom("0"), SExpr::str("")]),
    ])
}

fn read_board_version(board: &SExpr) -> u32 {
    board
        .find_child("version")
        .and_then(|v| v.as_list())
        .and_then(|items| items.get(1))
        .and_then(|a| a.as_str())
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0)
}

fn read_inline_net_name(node: &SExpr) -> Option<String> {
    if let Some(net_node) = node.find_child("net") {
        if let Some(items) = net_node.as_list() {
            if items.len() == 2 {
                match &items[1] {
                    SExpr::Str(raw) if !raw.is_empty() => return Some(raw.clone()),
                    SExpr::Atom(raw) if !raw.is_empty() && raw.parse::<usize>().is_err() => {
                        return Some(raw.clone());
                    }
                    _ => {}
                }
            }
        }
    }
    if node.tag() == Some("zone") {
        if let Some(nn) = node
            .find_child("net_name")
            .and_then(|n| n.as_list())
            .and_then(|v| v.get(1))
            .and_then(|v| v.as_str())
        {
            if !nn.is_empty() {
                return Some(nn.to_string());
            }
        }
    }
    None
}

fn read_board_nets(board: &SExpr) -> (NetStyle, HashMap<usize, String>, HashMap<String, usize>) {
    let mut code_to_name: HashMap<usize, String> = HashMap::new();
    let mut name_to_code: HashMap<String, usize> = HashMap::new();
    let mut saw_named_top = false;
    let mut saw_numbered_nonzero = false;
    let mut has_top_level_net_decl = false;

    for child in board.find_children("net") {
        let Some(items) = child.as_list() else {
            continue;
        };
        has_top_level_net_decl = true;
        if items.len() == 2 {
            if let Some(name) = items[1].as_str() {
                saw_named_top = true;
                let code = code_to_name.len() + 1;
                code_to_name.insert(code, name.to_string());
                if !name.is_empty() {
                    name_to_code.insert(name.to_string(), code);
                }
            }
        } else if items.len() >= 3 {
            if let (Some(c_str), Some(name)) = (items[1].as_str(), items[2].as_str()) {
                if let Ok(code) = c_str.parse::<usize>() {
                    if code != 0 {
                        saw_numbered_nonzero = true;
                    }
                    code_to_name.insert(code, name.to_string());
                    if !name.is_empty() {
                        name_to_code.insert(name.to_string(), code);
                    }
                }
            }
        }
    }

    // Scan inline named nets on pads and copper items (KiCad 10 omits top-level (net ...) tables)
    let mut inline_net_names: BTreeSet<String> = BTreeSet::new();
    if let Some(children) = board.as_list() {
        for child in children.iter().skip(1) {
            match child.tag() {
                Some("footprint" | "module") => {
                    for pad in child.find_children("pad") {
                        if let Some(name) = read_inline_net_name(pad) {
                            inline_net_names.insert(name);
                        }
                    }
                }
                Some("segment" | "arc" | "via" | "zone") => {
                    if let Some(name) = read_inline_net_name(child) {
                        inline_net_names.insert(name);
                    }
                }
                _ => {}
            }
        }
    }

    let board_version = read_board_version(board);
    let style = if has_top_level_net_decl {
        if saw_named_top && !saw_numbered_nonzero {
            NetStyle::NamedWithTable
        } else {
            NetStyle::Numbered
        }
    } else if board_version >= 20250101 || !inline_net_names.is_empty() {
        NetStyle::InlineNamed
    } else {
        NetStyle::Numbered
    };

    if style == NetStyle::InlineNamed {
        let mut next_code = 1usize;
        for name in inline_net_names {
            if let std::collections::hash_map::Entry::Vacant(e) = name_to_code.entry(name) {
                code_to_name.insert(next_code, e.key().clone());
                e.insert(next_code);
                next_code += 1;
            }
        }
    }

    (style, code_to_name, name_to_code)
}

fn parse_at(node: &SExpr) -> (f64, f64, f64) {
    let Some(items) = node.as_list() else {
        return (0.0, 0.0, 0.0);
    };
    let x = items
        .get(1)
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    let y = items
        .get(2)
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    let r = items
        .get(3)
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    (x, y, r)
}

fn read_net_from_node(node: &SExpr, code_to_name: &HashMap<usize, String>) -> (usize, String) {
    let Some(net_node) = node.find_child("net") else {
        return (0, String::new());
    };
    let Some(items) = net_node.as_list() else {
        return (0, String::new());
    };
    if items.len() == 2 {
        match &items[1] {
            SExpr::Str(name) => (0, name.clone()),
            SExpr::Atom(first) => {
                if let Ok(code) = first.parse::<usize>() {
                    let name = code_to_name.get(&code).cloned().unwrap_or_default();
                    (code, name)
                } else {
                    (0, first.clone())
                }
            }
            SExpr::List(_) => (0, String::new()),
        }
    } else if items.len() >= 3 {
        let code = items[1]
            .as_str()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let name = items[2].as_str().unwrap_or("");
        let resolved = if name.is_empty() {
            code_to_name.get(&code).cloned().unwrap_or_default()
        } else {
            name.to_string()
        };
        (code, resolved)
    } else {
        (0, String::new())
    }
}

fn extract_fp_ref(fp: &SExpr) -> String {
    let Some(items) = fp.as_list() else {
        return String::new();
    };
    for c in items.iter().skip(1) {
        if let Some(sub) = c.as_list() {
            if sub.first().and_then(|s| s.as_str()) == Some("property")
                && sub.get(1).and_then(|s| s.as_str()) == Some("Reference")
            {
                if let Some(val) = sub.get(2).and_then(|s| s.as_str()) {
                    return val.to_string();
                }
            }
        }
    }
    for c in items.iter().skip(1) {
        if let Some(sub) = c.as_list() {
            if sub.first().and_then(|s| s.as_str()) == Some("fp_text")
                && sub.get(1).and_then(|s| s.as_str()) == Some("reference")
            {
                if let Some(val) = sub.get(2).and_then(|s| s.as_str()) {
                    return val.to_string();
                }
            }
        }
    }
    String::new()
}

fn extract_fp_uuid_key(fp: &SExpr) -> String {
    if let Some(ts) = fp
        .find_child("tstamp")
        .and_then(|n| n.as_list())
        .and_then(|v| v.get(1))
        .and_then(|v| v.as_str())
    {
        if !ts.is_empty() {
            return ts.to_string();
        }
    }
    if let Some(path) = fp
        .find_child("path")
        .and_then(|n| n.as_list())
        .and_then(|v| v.get(1))
        .and_then(|v| v.as_str())
    {
        let trimmed = path.trim_start_matches('/');
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    String::new()
}

fn is_board_only_fp(fp: &SExpr) -> bool {
    fp.find_children("attr").iter().any(|attr| {
        attr.as_list()
            .is_some_and(|items| items.iter().skip(1).any(|a| a.as_str() == Some("board_only")))
    })
}

fn inspect_existing_footprints(
    board: &SExpr,
    code_to_name: &HashMap<usize, String>,
) -> Vec<ExistingFpInfo> {
    let mut result = Vec::new();
    let Some(children) = board.as_list() else {
        return result;
    };

    for child in children.iter().skip(1) {
        if !matches!(child.tag(), Some("footprint" | "module")) {
            continue;
        }
        let fp_name = child
            .as_list()
            .and_then(|v| v.get(1))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let refdes = extract_fp_ref(child);
        let uuid_key = extract_fp_uuid_key(child);
        let board_only = is_board_only_fp(child);
        let layer = child
            .find_child("layer")
            .and_then(|n| n.as_list())
            .and_then(|v| v.get(1))
            .and_then(|v| v.as_str())
            .unwrap_or("F.Cu")
            .to_string();
        let (x, y, rot) = child
            .find_child("at")
            .map(parse_at)
            .unwrap_or((0.0, 0.0, 0.0));

        let mut pads = Vec::new();
        for pad in child.find_children("pad") {
            let pad_num = pad
                .as_list()
                .and_then(|v| v.get(1))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let (lx, ly, _) = pad
                .find_child("at")
                .map(parse_at)
                .unwrap_or((0.0, 0.0, 0.0));
            let (gx, gy) = transform_kicad_point(x, y, rot, lx, ly);
            let (_, net_name) = read_net_from_node(pad, code_to_name);
            pads.push((pad_num, net_name, gx, gy));
        }

        result.push(ExistingFpInfo {
            footprint: fp_name,
            refdes,
            uuid_key,
            board_only,
            layer,
            x,
            y,
            rot,
            pads,
        });
    }

    result
}

fn inspect_copper_items(
    board: &SExpr,
    code_to_name: &HashMap<usize, String>,
) -> Vec<CopperItem> {
    let mut items = Vec::new();
    let Some(children) = board.as_list() else {
        return items;
    };

    for child in children.iter().skip(1) {
        match child.tag() {
            Some("segment") => {
                let (net_code, net_name) = read_net_from_node(child, code_to_name);
                let layer = child
                    .find_child("layer")
                    .and_then(|l| l.as_list())
                    .and_then(|v| v.get(1))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let mut pts = Vec::new();
                if let Some(s) = child.find_child("start") {
                    let (x, y, _) = parse_at(s);
                    pts.push((x, y));
                }
                if let Some(e) = child.find_child("end") {
                    let (x, y, _) = parse_at(e);
                    pts.push((x, y));
                }
                items.push(CopperItem {
                    kind: "segment",
                    net_code,
                    net_name,
                    layer,
                    points: pts,
                });
            }
            Some("arc") => {
                let (net_code, net_name) = read_net_from_node(child, code_to_name);
                let layer = child
                    .find_child("layer")
                    .and_then(|l| l.as_list())
                    .and_then(|v| v.get(1))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let mut pts = Vec::new();
                if let Some(s) = child.find_child("start") {
                    let (x, y, _) = parse_at(s);
                    pts.push((x, y));
                }
                if let Some(e) = child.find_child("end") {
                    let (x, y, _) = parse_at(e);
                    pts.push((x, y));
                }
                items.push(CopperItem {
                    kind: "arc",
                    net_code,
                    net_name,
                    layer,
                    points: pts,
                });
            }
            Some("via") => {
                let (net_code, net_name) = read_net_from_node(child, code_to_name);
                let mut pts = Vec::new();
                if let Some(a) = child.find_child("at") {
                    let (x, y, _) = parse_at(a);
                    pts.push((x, y));
                }
                items.push(CopperItem {
                    kind: "via",
                    net_code,
                    net_name,
                    layer: Some("*.Cu".into()),
                    points: pts,
                });
            }
            Some("zone") => {
                let (net_code, mut net_name) = read_net_from_node(child, code_to_name);
                if net_name.is_empty() {
                    if let Some(nn) = child
                        .find_child("net_name")
                        .and_then(|n| n.as_list())
                        .and_then(|v| v.get(1))
                        .and_then(|v| v.as_str())
                    {
                        net_name = nn.to_string();
                    }
                }
                let layer = child
                    .find_child("layer")
                    .and_then(|l| l.as_list())
                    .and_then(|v| v.get(1))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                items.push(CopperItem {
                    kind: "zone",
                    net_code,
                    net_name,
                    layer,
                    points: Vec::new(),
                });
            }
            _ => {}
        }
    }

    items
}

fn flip_layer_name(layer: &str) -> String {
    if let Some(rest) = layer.strip_prefix("F.") {
        format!("B.{}", rest)
    } else if let Some(rest) = layer.strip_prefix("B.") {
        format!("F.{}", rest)
    } else {
        layer.to_string()
    }
}

fn flip_footprint_to_back(fp: &mut SExpr) {
    fn visit(node: &mut SExpr) {
        if let Some(items) = node.as_list_mut() {
            let tag = items.first().and_then(|n| n.as_str()).map(|s| s.to_string());
            match tag.as_deref() {
                Some("layer") => {
                    if let Some(SExpr::Str(s) | SExpr::Atom(s)) = items.get_mut(1) {
                        *s = flip_layer_name(s);
                    }
                }
                Some("layers") => {
                    for item in items.iter_mut().skip(1) {
                        if let SExpr::Str(s) | SExpr::Atom(s) = item {
                            *s = flip_layer_name(s);
                        }
                    }
                }
                Some("at" | "start" | "end" | "mid" | "center" | "xy") => {
                    if let Some(SExpr::Atom(y_str)) = items.get_mut(2) {
                        if let Ok(y) = y_str.parse::<f64>() {
                            *y_str = fmt_num(-y);
                        }
                    }
                }
                _ => {
                    for child in items.iter_mut().skip(1) {
                        visit(child);
                    }
                }
            }
        }
    }

    if let Some(items) = fp.as_list_mut() {
        for child in items.iter_mut().skip(1) {
            // Do not negate footprint-level (at x y rot)
            if child.tag() == Some("at") {
                continue;
            }
            visit(child);
        }
    }
}

fn apply_rotation_to_children(fp: &mut SExpr, delta_deg: f64) {
    if delta_deg.rem_euclid(360.0).abs() < 1e-6 {
        return;
    }
    let Some(items) = fp.as_list_mut() else {
        return;
    };
    for child in items.iter_mut().skip(1) {
        if !matches!(child.tag(), Some("pad" | "property" | "fp_text")) {
            continue;
        }
        if let Some(at_node) = child.find_child_mut("at") {
            if let Some(at_items) = at_node.as_list_mut() {
                if at_items.len() >= 4 {
                    if let Some(cur) = at_items[3].as_str().and_then(|s| s.parse::<f64>().ok()) {
                        let next = (cur + delta_deg).rem_euclid(360.0);
                        at_items[3] = SExpr::atom(fmt_num(next));
                    } else {
                        let next = delta_deg.rem_euclid(360.0);
                        at_items.insert(3, SExpr::atom(fmt_num(next)));
                    }
                } else if at_items.len() == 3 {
                    let next = delta_deg.rem_euclid(360.0);
                    at_items.push(SExpr::atom(fmt_num(next)));
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn instantiate_footprint_from_mod(
    mod_sexpr: &SExpr,
    fp_id: &str,
    uuid: &str,
    x: f64,
    y: f64,
    rot: f64,
    target_layer: &str,
    use_kicad10_uuid: bool,
) -> Result<SExpr, String> {
    let Some(src_items) = mod_sexpr.as_list() else {
        return Err(format!("Footprint '{}' is not an S-expression list", fp_id));
    };
    let head = src_items.first().and_then(|s| s.as_str()).unwrap_or("");
    if head != "footprint" && head != "module" {
        return Err(format!(
            "Footprint '{}' root tag expected 'footprint' or 'module', found '{}'",
            fp_id, head
        ));
    }

    let mut out = Vec::new();
    out.push(SExpr::atom("footprint"));
    out.push(SExpr::str(fp_id));

    let mut src_layer = String::from("F.Cu");
    let mut body = Vec::new();
    for item in src_items.iter().skip(2) {
        match item.tag() {
            Some("version" | "generator" | "generator_version" | "tstamp" | "path" | "uuid" | "at") => {
                continue;
            }
            Some("layer") => {
                if let Some(l) = item
                    .as_list()
                    .and_then(|v| v.get(1))
                    .and_then(|v| v.as_str())
                {
                    src_layer = l.to_string();
                }
            }
            _ => body.push(item.clone()),
        }
    }

    out.push(SExpr::list(vec![
        SExpr::atom("layer"),
        SExpr::str(src_layer.clone()),
    ]));
    if use_kicad10_uuid {
        out.push(SExpr::list(vec![SExpr::atom("uuid"), SExpr::str(uuid)]));
    } else {
        out.push(SExpr::list(vec![SExpr::atom("tstamp"), SExpr::str(uuid)]));
    }

    let mut at_vec = vec![SExpr::atom("at"), SExpr::atom(fmt_num(x)), SExpr::atom(fmt_num(y))];
    if rot.rem_euclid(360.0).abs() > 1e-6 {
        at_vec.push(SExpr::atom(fmt_num(rot.rem_euclid(360.0))));
    }
    out.push(SExpr::list(at_vec));
    out.push(SExpr::list(vec![
        SExpr::atom("path"),
        SExpr::str(format!("/{}", uuid)),
    ]));
    out.extend(body);

    let mut fp = SExpr::list(out);
    if target_layer != src_layer && target_layer == "B.Cu" && src_layer == "F.Cu" {
        flip_footprint_to_back(&mut fp);
    } else if target_layer != src_layer {
        if let Some(l) = fp.find_child_mut("layer") {
            *l = SExpr::list(vec![SExpr::atom("layer"), SExpr::str(target_layer)]);
        }
    }
    if rot.rem_euclid(360.0).abs() > 1e-6 {
        apply_rotation_to_children(&mut fp, rot);
    }

    Ok(fp)
}

fn set_text_field(fp: &mut SExpr, key: &str, value: &str, layer: &str) -> Option<String> {
    let items = fp.as_list_mut()?;

    // 1. Modern (property "<Key>" "<Value>" ...)
    for child in items.iter_mut().skip(1) {
        if let Some(sub) = child.as_list_mut() {
            if sub.first().and_then(|s| s.as_str()) == Some("property")
                && sub.get(1).and_then(|s| s.as_str()) == Some(key)
            {
                let old = sub
                    .get(2)
                    .and_then(|s| s.as_str())
                    .unwrap_or("")
                    .to_string();
                if old != value {
                    if sub.len() > 2 {
                        sub[2] = SExpr::str(value);
                    } else {
                        sub.push(SExpr::str(value));
                    }
                    return Some(format!("{}: '{}' -> '{}'", key, old, value));
                }
                return None;
            }
        }
    }

    // 2. Legacy (fp_text reference|value "<Value>" ...)
    let legacy_key = key.to_lowercase();
    if legacy_key == "reference" || legacy_key == "value" {
        for child in items.iter_mut().skip(1) {
            if let Some(sub) = child.as_list_mut() {
                if sub.first().and_then(|s| s.as_str()) == Some("fp_text")
                    && sub.get(1).and_then(|s| s.as_str()) == Some(legacy_key.as_str())
                {
                    let old = sub
                        .get(2)
                        .and_then(|s| s.as_str())
                        .unwrap_or("")
                        .to_string();
                    if old != value {
                        if sub.len() > 2 {
                            sub[2] = SExpr::str(value);
                        } else {
                            sub.push(SExpr::str(value));
                        }
                        return Some(format!("{}: '{}' -> '{}'", key, old, value));
                    }
                    return None;
                }
            }
        }
    }

    // 3. Not found: insert new hidden property
    let prop_layer = if key == "Reference" {
        if layer == "B.Cu" { "B.SilkS" } else { "F.SilkS" }
    } else if layer == "B.Cu" {
        "B.Fab"
    } else {
        "F.Fab"
    };
    let mut prop = vec![
        SExpr::atom("property"),
        SExpr::str(key),
        SExpr::str(value),
        SExpr::list(vec![
            SExpr::atom("at"),
            SExpr::atom("0"),
            SExpr::atom("0"),
            SExpr::atom("0"),
        ]),
        SExpr::list(vec![SExpr::atom("layer"), SExpr::str(prop_layer)]),
    ];
    if key != "Reference" && key != "Value" {
        prop.push(SExpr::list(vec![SExpr::atom("hide"), SExpr::atom("yes")]));
    }
    prop.push(SExpr::list(vec![
        SExpr::atom("effects"),
        SExpr::list(vec![
            SExpr::atom("font"),
            SExpr::list(vec![
                SExpr::atom("size"),
                SExpr::atom("1"),
                SExpr::atom("1"),
            ]),
            SExpr::list(vec![SExpr::atom("thickness"), SExpr::atom("0.15")]),
        ]),
    ]));
    items.push(SExpr::list(prop));
    Some(format!("{}: <none> -> '{}'", key, value))
}

fn update_existing_property(fp: &mut SExpr, key: &str, value: &str) -> Option<String> {
    let items = fp.as_list_mut()?;
    for child in items.iter_mut().skip(1) {
        if let Some(sub) = child.as_list_mut() {
            if sub.first().and_then(|s| s.as_str()) == Some("property")
                && sub.get(1).and_then(|s| s.as_str()) == Some(key)
            {
                let old = sub
                    .get(2)
                    .and_then(|s| s.as_str())
                    .unwrap_or("")
                    .to_string();
                if old != value {
                    if sub.len() > 2 {
                        sub[2] = SExpr::str(value);
                    } else {
                        sub.push(SExpr::str(value));
                    }
                    return Some(format!("{}: '{}' -> '{}'", key, old, value));
                }
                return None;
            }
        }
    }
    None
}

fn remove_property(fp: &mut SExpr, key: &str) -> bool {
    let Some(items) = fp.as_list_mut() else {
        return false;
    };
    let before = items.len();
    let mut idx = 0;
    items.retain(|c| {
        let keep = idx == 0
            || !c.as_list().is_some_and(|sub| {
                sub.first().and_then(|s| s.as_str()) == Some("property")
                    && sub.get(1).and_then(|s| s.as_str()) == Some(key)
            });
        idx += 1;
        keep
    });
    items.len() != before
}

fn sync_footprint_metadata_and_pads(
    fp: &mut SExpr,
    comp: &FlatComponent,
    pad_to_ir_net: &HashMap<&str, &str>,
    net_style: NetStyle,
    net_name_to_code: &HashMap<String, usize>,
    old_code_to_name: &HashMap<usize, String>,
) -> (Vec<String>, Vec<(String, String, String)>) {
    let mut changes = Vec::new();
    let mut pad_net_changes: Vec<(String, String, String)> = Vec::new(); // (pad_num, old_net, new_net)

    let fp_layer = fp
        .find_child("layer")
        .and_then(|n| n.as_list())
        .and_then(|v| v.get(1))
        .and_then(|v| v.as_str())
        .unwrap_or("F.Cu")
        .to_string();

    // Ensure tstamp / path matches comp.uuid
    let cur_uuid_key = extract_fp_uuid_key(fp);
    if cur_uuid_key != comp.uuid {
        if let Some(ts) = fp.find_child_mut("tstamp") {
            *ts = SExpr::list(vec![SExpr::atom("tstamp"), SExpr::str(&comp.uuid)]);
        } else if let Some(path_node) = fp.find_child_mut("path") {
            *path_node = SExpr::list(vec![
                SExpr::atom("path"),
                SExpr::str(format!("/{}", comp.uuid)),
            ]);
        } else if let Some(items) = fp.as_list_mut() {
            let insert_at = items.len().min(3);
            if net_style == NetStyle::InlineNamed {
                items.insert(
                    insert_at,
                    SExpr::list(vec![
                        SExpr::atom("path"),
                        SExpr::str(format!("/{}", comp.uuid)),
                    ]),
                );
            } else {
                items.insert(
                    insert_at,
                    SExpr::list(vec![SExpr::atom("tstamp"), SExpr::str(&comp.uuid)]),
                );
            }
        }
        changes.push(format!("uuid: '{}' -> '{}'", cur_uuid_key, comp.uuid));
    }

    // Reference
    if let Some(chg) = set_text_field(fp, "Reference", &comp.refdes, &fp_layer) {
        changes.push(chg);
    }

    // Value
    let target_val = comp
        .value
        .as_deref()
        .or(comp.mpn.as_deref())
        .unwrap_or(&comp.module_name);
    if let Some(chg) = set_text_field(fp, "Value", target_val, &fp_layer) {
        changes.push(chg);
    }

    // Footprint property: only update if already present (KiCad 10 omits it after upgrade)
    if let Some(chg) = update_existing_property(fp, "Footprint", &comp.footprint) {
        changes.push(chg);
    }

    // MPN
    if let Some(mpn) = &comp.mpn {
        if let Some(chg) = set_text_field(fp, "mpn", mpn, &fp_layer) {
            changes.push(chg);
        }
    } else if remove_property(fp, "mpn") {
        changes.push("mpn: removed".into());
    }

    // Custom properties
    for (k, v) in &comp.properties {
        if matches!(k.as_str(), "Reference" | "Value" | "Footprint" | "mpn" | "dnp") {
            continue;
        }
        if let Some(chg) = set_text_field(fp, k, v, &fp_layer) {
            changes.push(chg);
        }
    }

    // DNP flag
    let has_attr_dnp = fp.find_children("attr").iter().any(|a| {
        a.as_list()
            .is_some_and(|v| v.iter().skip(1).any(|x| x.as_str() == Some("dnp")))
    });
    let has_prop_dnp = fp.as_list().is_some_and(|items| {
        items.iter().skip(1).any(|c| {
            c.as_list().is_some_and(|sub| {
                sub.first().and_then(|s| s.as_str()) == Some("property")
                    && sub.get(1).and_then(|s| s.as_str()) == Some("dnp")
            })
        })
    });
    let currently_dnp = has_attr_dnp || has_prop_dnp;
    if comp.dnp != currently_dnp {
        if comp.dnp {
            if let Some(attr) = fp.find_child_mut("attr") {
                if let Some(v) = attr.as_list_mut() {
                    if !v.iter().skip(1).any(|x| x.as_str() == Some("dnp")) {
                        v.push(SExpr::atom("dnp"));
                    }
                }
            } else if let Some(items) = fp.as_list_mut() {
                items.push(SExpr::list(vec![SExpr::atom("attr"), SExpr::atom("dnp")]));
            }
            changes.push("dnp: false -> true".into());
        } else {
            remove_property(fp, "dnp");
            if let Some(items) = fp.as_list_mut() {
                for child in items.iter_mut().skip(1) {
                    if child.tag() == Some("attr") {
                        if let Some(v) = child.as_list_mut() {
                            let mut idx = 0;
                            v.retain(|x| {
                                let keep = idx == 0 || x.as_str() != Some("dnp");
                                idx += 1;
                                keep
                            });
                        }
                    }
                }
                // Drop now-empty (attr) nodes
                let mut idx = 0;
                items.retain(|c| {
                    let keep = idx == 0
                        || !(c.tag() == Some("attr")
                            && c.as_list().is_some_and(|v| v.len() <= 1));
                    idx += 1;
                    keep
                });
            }
            changes.push("dnp: true -> false".into());
        }
    }

    // Pad net assignments
    if let Some(items) = fp.as_list_mut() {
        for child in items.iter_mut().skip(1) {
            if child.tag() != Some("pad") {
                continue;
            }
            let pad_num = child
                .as_list()
                .and_then(|v| v.get(1))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if pad_num.is_empty() {
                continue;
            }
            let (old_code, old_net) = read_net_from_node(child, old_code_to_name);
            let target_net = pad_to_ir_net.get(pad_num.as_str()).copied();

            match target_net {
                Some(new_net) => {
                    let target_code = net_name_to_code.get(new_net).copied().unwrap_or(0);
                    let needs_update = if net_style.is_named() {
                        old_net != new_net
                    } else {
                        old_net != new_net || old_code != target_code
                    };
                    if needs_update {
                        child.remove_children("net");
                        let new_net_expr = if net_style.is_named() {
                            SExpr::list(vec![SExpr::atom("net"), SExpr::str(new_net)])
                        } else {
                            SExpr::list(vec![
                                SExpr::atom("net"),
                                SExpr::atom(target_code.to_string()),
                                SExpr::str(new_net),
                            ])
                        };
                        if let Some(pad_items) = child.as_list_mut() {
                            pad_items.push(new_net_expr);
                        }
                        if old_net != new_net {
                            changes.push(format!(
                                "pad {} net: '{}' -> '{}'",
                                pad_num, old_net, new_net
                            ));
                            pad_net_changes.push((pad_num, old_net, new_net.to_string()));
                        }
                    }
                }
                None => {
                    if !old_net.is_empty() {
                        child.remove_children("net");
                        changes.push(format!("pad {} net: '{}' -> <unconnected>", pad_num, old_net));
                        pad_net_changes.push((pad_num, old_net, String::new()));
                    }
                }
            }
        }
    }

    (changes, pad_net_changes)
}

fn compute_staging_origin(existing_fps: &[ExistingFpInfo]) -> (f64, f64) {
    if existing_fps.is_empty() {
        return (100.0, 100.0);
    }
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    for fp in existing_fps {
        if fp.x > max_x {
            max_x = fp.x;
        }
        if fp.y < min_y {
            min_y = fp.y;
        }
    }
    (round4(max_x + 15.0), round4(min_y))
}

/// Synchronize an existing (or brand-new) `.kicad_pcb` content against an elaborated `FlatNetlistIR`.
///
/// Validates all mappings and footprint library lookups completely before returning modified content.
pub fn sync_board(
    ir: &FlatNetlistIR,
    existing_board_content: Option<&str>,
    board_path_display: &str,
    resolver: &FootprintResolver,
    dry_run: bool,
) -> SyncOutput {
    let created_board = existing_board_content.is_none();
    let mut board = match existing_board_content {
        Some(text) => match parse_sexpr(text) {
            Ok(sexpr) => {
                if sexpr.tag() != Some("kicad_pcb") {
                    return SyncOutput {
                        plan: SyncPlan {
                            board_path: board_path_display.to_string(),
                            dry_run,
                            created_board,
                            changed: false,
                            written: false,
                            added: vec![],
                            replaced: vec![],
                            updated: vec![],
                            removed: vec![],
                            nets_added: vec![],
                            nets_removed: vec![],
                            stale_connections: vec![],
                            errors: vec![SyncErrorItem {
                                kind: "pcb-parse-error".into(),
                                component_ref: None,
                                footprint: None,
                                message: format!(
                                    "Expected root tag 'kicad_pcb', found '{}'",
                                    sexpr.tag().unwrap_or("<none>")
                                ),
                            }],
                        },
                        board_content: None,
                    };
                }
                sexpr
            }
            Err(e) => {
                return SyncOutput {
                    plan: SyncPlan {
                        board_path: board_path_display.to_string(),
                        dry_run,
                        created_board,
                        changed: false,
                        written: false,
                        added: vec![],
                        replaced: vec![],
                        updated: vec![],
                        removed: vec![],
                        nets_added: vec![],
                        nets_removed: vec![],
                        stale_connections: vec![],
                        errors: vec![SyncErrorItem {
                            kind: "pcb-parse-error".into(),
                            component_ref: None,
                            footprint: None,
                            message: format!("Failed to parse board S-expression: {}", e),
                        }],
                    },
                    board_content: None,
                };
            }
        },
        None => new_board_skeleton(),
    };

    let (net_style, old_code_to_name, old_name_to_code) = read_board_nets(&board);
    let existing_fps = inspect_existing_footprints(&board, &old_code_to_name);
    let copper_items = inspect_copper_items(&board, &old_code_to_name);

    let mut errors: Vec<SyncErrorItem> = Vec::new();

    // 1. Validate board footprints for conflicting UUIDs / duplicate untracked refs
    let mut fp_by_uuid: HashMap<String, usize> = HashMap::new(); // uuid -> index in existing_fps
    let mut untracked_by_ref: HashMap<String, Vec<usize>> = HashMap::new();

    for (i, fp) in existing_fps.iter().enumerate() {
        if fp.board_only {
            continue;
        }
        if !fp.uuid_key.is_empty() {
            if let Some(&prev_idx) = fp_by_uuid.get(&fp.uuid_key) {
                errors.push(SyncErrorItem {
                    kind: "conflicting-mapping".into(),
                    component_ref: Some(fp.refdes.clone()),
                    footprint: Some(fp.footprint.clone()),
                    message: format!(
                        "Conflicting board UUID '{}': shared by footprints '{}' and '{}'",
                        fp.uuid_key, existing_fps[prev_idx].refdes, fp.refdes
                    ),
                });
            } else {
                fp_by_uuid.insert(fp.uuid_key.clone(), i);
            }
        } else if !fp.refdes.is_empty() {
            untracked_by_ref.entry(fp.refdes.clone()).or_default().push(i);
        }
    }

    // 2. Match IR components to existing board footprints
    // comp_idx -> Option<existing_fps_idx>
    let mut comp_matches: Vec<Option<usize>> = vec![None; ir.components.len()];
    let mut claimed_existing: HashSet<usize> = HashSet::new();

    for (ci, comp) in ir.components.iter().enumerate() {
        let matched = fp_by_uuid
            .get(&comp.uuid)
            .or_else(|| fp_by_uuid.get(&comp.identity_key))
            .copied();

        if let Some(ei) = matched {
            if !claimed_existing.insert(ei) {
                errors.push(SyncErrorItem {
                    kind: "conflicting-mapping".into(),
                    component_ref: Some(comp.refdes.clone()),
                    footprint: Some(comp.footprint.clone()),
                    message: format!(
                        "Conflicting mapping: multiple circuit components match board footprint '{}' (UUID '{}')",
                        existing_fps[ei].refdes, existing_fps[ei].uuid_key
                    ),
                });
            } else {
                comp_matches[ci] = Some(ei);
            }
        } else if let Some(candidates) = untracked_by_ref.get(&comp.refdes) {
            if candidates.len() > 1 {
                errors.push(SyncErrorItem {
                    kind: "conflicting-mapping".into(),
                    component_ref: Some(comp.refdes.clone()),
                    footprint: Some(comp.footprint.clone()),
                    message: format!(
                        "Conflicting mapping: multiple board footprints without UUID share reference '{}'",
                        comp.refdes
                    ),
                });
            } else if let Some(&ei) = candidates.first() {
                if !claimed_existing.insert(ei) {
                    errors.push(SyncErrorItem {
                        kind: "conflicting-mapping".into(),
                        component_ref: Some(comp.refdes.clone()),
                        footprint: Some(comp.footprint.clone()),
                        message: format!(
                            "Conflicting mapping: board footprint '{}' already claimed by another component",
                            existing_fps[ei].refdes
                        ),
                    });
                } else {
                    comp_matches[ci] = Some(ei);
                }
            }
        }
    }

    // 3. Pre-resolve all .kicad_mod files needed for Added or Replaced components BEFORE modifying anything
    let mut loaded_mods: HashMap<String, SExpr> = HashMap::new();
    for (ci, comp) in ir.components.iter().enumerate() {
        let needs_load = match comp_matches[ci] {
            None => true,
            Some(ei) => existing_fps[ei].footprint != comp.footprint,
        };
        if needs_load {
            if comp.footprint.is_empty() {
                errors.push(SyncErrorItem {
                    kind: "unresolved-footprint".into(),
                    component_ref: Some(comp.refdes.clone()),
                    footprint: None,
                    message: format!(
                        "Component '{}' ({}) has no footprint specified",
                        comp.refdes, comp.path
                    ),
                });
                continue;
            }
            if !loaded_mods.contains_key(&comp.footprint) {
                match resolver.resolve_mod_content(&comp.footprint) {
                    Ok(mod_content) => match parse_sexpr(&mod_content) {
                        Ok(sexpr) => {
                            loaded_mods.insert(comp.footprint.clone(), sexpr);
                        }
                        Err(e) => {
                            errors.push(SyncErrorItem {
                                kind: "footprint-parse-error".into(),
                                component_ref: Some(comp.refdes.clone()),
                                footprint: Some(comp.footprint.clone()),
                                message: format!(
                                    "Failed to parse footprint '{}': {}",
                                    comp.footprint, e
                                ),
                            });
                        }
                    },
                    Err(e) => {
                        errors.push(SyncErrorItem {
                            kind: "unresolved-footprint".into(),
                            component_ref: Some(comp.refdes.clone()),
                            footprint: Some(comp.footprint.clone()),
                            message: format!(
                                "Failed to resolve footprint '{}' for '{}': {}",
                                comp.footprint, comp.refdes, e
                            ),
                        });
                    }
                }
            }
        }
    }

    if !errors.is_empty() {
        return SyncOutput {
            plan: SyncPlan {
                board_path: board_path_display.to_string(),
                dry_run,
                created_board,
                changed: false,
                written: false,
                added: vec![],
                replaced: vec![],
                updated: vec![],
                removed: vec![],
                nets_added: vec![],
                nets_removed: vec![],
                stale_connections: vec![],
                errors,
            },
            board_content: None,
        };
    }

    // 4. Reconcile net table while preserving existing net codes and avoiding codes used by stale copper
    let ir_net_names: BTreeSet<String> = ir.nets.iter().map(|n| n.name.clone()).collect();
    let old_net_names: BTreeSet<String> = old_name_to_code.keys().cloned().collect();

    let nets_added: Vec<String> = ir_net_names.difference(&old_net_names).cloned().collect();
    let nets_removed: Vec<String> = old_net_names.difference(&ir_net_names).cloned().collect();
    let removed_net_set: HashSet<&str> = nets_removed.iter().map(|s| s.as_str()).collect();

    let mut reserved_codes: HashSet<usize> = HashSet::new();
    reserved_codes.insert(0);
    for copper in &copper_items {
        if copper.net_code != 0 {
            reserved_codes.insert(copper.net_code);
        }
    }

    let mut new_name_to_code: HashMap<String, usize> = HashMap::new();
    let mut max_code = old_code_to_name.keys().copied().max().unwrap_or(0);
    for c in &reserved_codes {
        if *c > max_code {
            max_code = *c;
        }
    }

    // Keep existing codes for surviving nets
    for name in &ir_net_names {
        if let Some(&old_code) = old_name_to_code.get(name) {
            new_name_to_code.insert(name.clone(), old_code);
            reserved_codes.insert(old_code);
        }
    }
    // Allocate fresh codes for added nets deterministically
    for name in &nets_added {
        max_code += 1;
        while reserved_codes.contains(&max_code) {
            max_code += 1;
        }
        new_name_to_code.insert(name.clone(), max_code);
        reserved_codes.insert(max_code);
    }

    // Build pad -> IR net lookup per component path
    let mut comp_pad_nets: HashMap<String, HashMap<&str, &str>> = HashMap::new();
    for net in &ir.nets {
        for pad in &net.pads {
            comp_pad_nets
                .entry(pad.component_path.clone())
                .or_default()
                .insert(pad.pad_number.as_str(), net.name.as_str());
        }
    }

    // 5. Update top-level net declarations on boards that maintain a top-level net table
    //    (KiCad 10 InlineNamed boards store nets strictly inline on pads/copper).
    let net_table_changed = net_style != NetStyle::InlineNamed
        && (created_board || !nets_added.is_empty() || !nets_removed.is_empty());
    if net_table_changed {
        let mut net_nodes: Vec<SExpr> = Vec::new();
        net_nodes.push(SExpr::list(vec![
            SExpr::atom("net"),
            SExpr::atom("0"),
            SExpr::str(""),
        ]));
        match net_style {
            NetStyle::NamedWithTable => {
                for name in &ir_net_names {
                    net_nodes.push(SExpr::list(vec![SExpr::atom("net"), SExpr::str(name)]));
                }
            }
            NetStyle::Numbered => {
                let mut sorted_nets: Vec<(usize, &String)> = new_name_to_code
                    .iter()
                    .map(|(n, &c)| (c, n))
                    .collect();
                sorted_nets.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
                for (code, name) in sorted_nets {
                    net_nodes.push(SExpr::list(vec![
                        SExpr::atom("net"),
                        SExpr::atom(code.to_string()),
                        SExpr::str(name),
                    ]));
                }
            }
            NetStyle::InlineNamed => {}
        }

        if let Some(children) = board.as_list_mut() {
            let first_net_pos = children
                .iter()
                .position(|c| c.tag() == Some("net"))
                .or_else(|| {
                    children
                        .iter()
                        .position(|c| c.tag() == Some("setup"))
                        .map(|p| p + 1)
                })
                .unwrap_or(children.len());

            // Remove old top-level net declarations
            let mut idx = 0;
            let mut removed_before_pos = 0;
            children.retain(|c| {
                let is_net = idx > 0 && c.tag() == Some("net");
                if is_net && idx < first_net_pos {
                    removed_before_pos += 1;
                }
                idx += 1;
                !is_net
            });
            let insert_pos = (first_net_pos - removed_before_pos).min(children.len());
            children.splice(insert_pos..insert_pos, net_nodes);
        }
    }

    // Re-locate existing footprints' indices in `board` after net splicing
    let mut board_fp_indices: Vec<usize> = Vec::new();
    if let Some(children) = board.as_list() {
        for (idx, c) in children.iter().enumerate().skip(1) {
            if matches!(c.tag(), Some("footprint" | "module")) {
                board_fp_indices.push(idx);
            }
        }
    }
    debug_assert_eq!(board_fp_indices.len(), existing_fps.len());

    // 6. Apply updates, replacements, additions, and removals
    let mut added: Vec<SyncComponentChange> = Vec::new();
    let mut replaced: Vec<SyncComponentChange> = Vec::new();
    let mut updated: Vec<SyncComponentChange> = Vec::new();
    let mut removed: Vec<SyncComponentChange> = Vec::new();

    // Track pads whose net/footprint/component changed for stale copper detection
    // (reason, comp_ref, pad_num, old_net, new_net, gx, gy)
    let mut changed_pads_for_stale: Vec<(&'static str, String, String, String, String, f64, f64)> =
        Vec::new();

    let (stage_x0, stage_y0) = compute_staging_origin(&existing_fps);
    let mut new_fps_to_append: Vec<SExpr> = Vec::new();
    let mut staged_idx = 0usize;

    let empty_pad_map: HashMap<&str, &str> = HashMap::new();

    for (ci, comp) in ir.components.iter().enumerate() {
        let pad_map = comp_pad_nets.get(&comp.path).unwrap_or(&empty_pad_map);

        match comp_matches[ci] {
            Some(ei) => {
                let info = &existing_fps[ei];
                let board_idx = board_fp_indices[ei];
                if info.footprint == comp.footprint {
                    // Update in place
                    let fp_node = &mut board.as_list_mut().unwrap()[board_idx];
                    let (details, pad_changes) = sync_footprint_metadata_and_pads(
                        fp_node,
                        comp,
                        pad_map,
                        net_style,
                        &new_name_to_code,
                        &old_code_to_name,
                    );
                    if !details.is_empty() {
                        let prev_ref = if info.refdes != comp.refdes {
                            Some(info.refdes.clone())
                        } else {
                            None
                        };
                        updated.push(SyncComponentChange {
                            refdes: comp.refdes.clone(),
                            path: comp.path.clone(),
                            uuid: comp.uuid.clone(),
                            footprint: comp.footprint.clone(),
                            previous_footprint: None,
                            previous_refdes: prev_ref,
                            details,
                        });
                    }
                    for (pnum, old_net, new_net) in pad_changes {
                        if !old_net.is_empty() {
                            if let Some((_, _, gx, gy)) =
                                info.pads.iter().find(|(pn, _, _, _)| pn == &pnum)
                            {
                                changed_pads_for_stale.push((
                                    "pad-net-changed",
                                    comp.refdes.clone(),
                                    pnum,
                                    old_net,
                                    new_net,
                                    *gx,
                                    *gy,
                                ));
                            }
                        }
                    }
                } else {
                    // Footprint replacement: preserve (at x y rot) and (layer)
                    let mod_sexpr = &loaded_mods[&comp.footprint];
                    let mut new_fp = match instantiate_footprint_from_mod(
                        mod_sexpr,
                        &comp.footprint,
                        &comp.uuid,
                        info.x,
                        info.y,
                        info.rot,
                        &info.layer,
                        net_style == NetStyle::InlineNamed,
                    ) {
                        Ok(f) => f,
                        Err(e) => {
                            errors.push(SyncErrorItem {
                                kind: "footprint-parse-error".into(),
                                component_ref: Some(comp.refdes.clone()),
                                footprint: Some(comp.footprint.clone()),
                                message: e,
                            });
                            continue;
                        }
                    };
                    let _ = sync_footprint_metadata_and_pads(
                        &mut new_fp,
                        comp,
                        pad_map,
                        net_style,
                        &new_name_to_code,
                        &old_code_to_name,
                    );
                    board.as_list_mut().unwrap()[board_idx] = new_fp;
                    replaced.push(SyncComponentChange {
                        refdes: comp.refdes.clone(),
                        path: comp.path.clone(),
                        uuid: comp.uuid.clone(),
                        footprint: comp.footprint.clone(),
                        previous_footprint: Some(info.footprint.clone()),
                        previous_refdes: if info.refdes != comp.refdes {
                            Some(info.refdes.clone())
                        } else {
                            None
                        },
                        details: vec![format!(
                            "footprint: '{}' -> '{}' (preserved placement ({}, {}) rot {}° on {})",
                            info.footprint,
                            comp.footprint,
                            fmt_num(info.x),
                            fmt_num(info.y),
                            fmt_num(info.rot),
                            info.layer
                        )],
                    });

                    for (pnum, old_net, gx, gy) in &info.pads {
                        if !old_net.is_empty() {
                            let new_net = pad_map.get(pnum.as_str()).copied().unwrap_or("");
                            changed_pads_for_stale.push((
                                "footprint-replaced",
                                comp.refdes.clone(),
                                pnum.clone(),
                                old_net.clone(),
                                new_net.to_string(),
                                *gx,
                                *gy,
                            ));
                        }
                    }
                }
            }
            None => {
                // Added component
                let sx = stage_x0 + (staged_idx % 8) as f64 * 10.0;
                let sy = stage_y0 + (staged_idx / 8) as f64 * 10.0;
                staged_idx += 1;
                let mod_sexpr = &loaded_mods[&comp.footprint];
                let mut new_fp = match instantiate_footprint_from_mod(
                    mod_sexpr,
                    &comp.footprint,
                    &comp.uuid,
                    sx,
                    sy,
                    0.0,
                    "F.Cu",
                    net_style == NetStyle::InlineNamed,
                ) {
                    Ok(f) => f,
                    Err(e) => {
                        errors.push(SyncErrorItem {
                            kind: "footprint-parse-error".into(),
                            component_ref: Some(comp.refdes.clone()),
                            footprint: Some(comp.footprint.clone()),
                            message: e,
                        });
                        continue;
                    }
                };
                let _ = sync_footprint_metadata_and_pads(
                    &mut new_fp,
                    comp,
                    pad_map,
                    net_style,
                    &new_name_to_code,
                    &old_code_to_name,
                );
                new_fps_to_append.push(new_fp);
                added.push(SyncComponentChange {
                    refdes: comp.refdes.clone(),
                    path: comp.path.clone(),
                    uuid: comp.uuid.clone(),
                    footprint: comp.footprint.clone(),
                    previous_footprint: None,
                    previous_refdes: None,
                    details: vec![format!("staged at ({}, {})", fmt_num(sx), fmt_num(sy))],
                });
            }
        }
    }

    if !errors.is_empty() {
        return SyncOutput {
            plan: SyncPlan {
                board_path: board_path_display.to_string(),
                dry_run,
                created_board,
                changed: false,
                written: false,
                added: vec![],
                replaced: vec![],
                updated: vec![],
                removed: vec![],
                nets_added: vec![],
                nets_removed: vec![],
                stale_connections: vec![],
                errors,
            },
            board_content: None,
        };
    }

    // Remove unmatched non-board_only footprints
    let mut board_indices_to_remove: HashSet<usize> = HashSet::new();
    for (ei, info) in existing_fps.iter().enumerate() {
        if info.board_only || claimed_existing.contains(&ei) {
            continue;
        }
        board_indices_to_remove.insert(board_fp_indices[ei]);
        removed.push(SyncComponentChange {
            refdes: info.refdes.clone(),
            path: String::new(),
            uuid: info.uuid_key.clone(),
            footprint: info.footprint.clone(),
            previous_footprint: None,
            previous_refdes: None,
            details: vec![],
        });
        for (pnum, old_net, gx, gy) in &info.pads {
            if !old_net.is_empty() {
                changed_pads_for_stale.push((
                    "component-removed",
                    info.refdes.clone(),
                    pnum.clone(),
                    old_net.clone(),
                    String::new(),
                    *gx,
                    *gy,
                ));
            }
        }
    }

    if !board_indices_to_remove.is_empty() {
        if let Some(children) = board.as_list_mut() {
            let mut idx = 0;
            children.retain(|_| {
                let keep = !board_indices_to_remove.contains(&idx);
                idx += 1;
                keep
            });
        }
    }

    if !new_fps_to_append.is_empty() {
        if let Some(children) = board.as_list_mut() {
            children.extend(new_fps_to_append);
        }
    }

    // 7. Surface stale connections requiring review
    let mut stale_connections: Vec<StaleConnection> = Vec::new();
    let mut seen_stale_keys: HashSet<String> = HashSet::new();

    // 7a. Copper items on removed nets
    for copper in &copper_items {
        if !copper.net_name.is_empty() && removed_net_set.contains(copper.net_name.as_str()) {
            let (x_mm, y_mm) = copper
                .points
                .first()
                .map(|&(x, y)| (Some(round4(x)), Some(round4(y))))
                .unwrap_or((None, None));
            let key = format!(
                "removed:{}:{}:{:?}:{:?}",
                copper.kind, copper.net_name, x_mm, y_mm
            );
            if seen_stale_keys.insert(key) {
                let loc = match (x_mm, y_mm) {
                    (Some(x), Some(y)) => format!(" at ({:.2}, {:.2})", x, y),
                    _ => String::new(),
                };
                stale_connections.push(StaleConnection {
                    reason: "net-removed".into(),
                    item_kind: copper.kind.into(),
                    net: copper.net_name.clone(),
                    component_ref: None,
                    pad: None,
                    layer: copper.layer.clone(),
                    x_mm,
                    y_mm,
                    message: format!(
                        "Stale {} on removed net '{}'{} requires review",
                        copper.kind, copper.net_name, loc
                    ),
                });
            }
        }
    }

    // 7b. Copper items touching pads whose net changed, footprint replaced, or component removed
    for (reason, comp_ref, pad_num, old_net, new_net, px, py) in &changed_pads_for_stale {
        for copper in &copper_items {
            if copper.net_name != *old_net {
                continue;
            }
            let touches = copper
                .points
                .iter()
                .any(|&(cx, cy)| (cx - px).hypot(cy - py) <= PAD_TOUCH_TOLERANCE_MM);
            if !touches {
                continue;
            }
            let key = format!(
                "pad:{}:{}:{}:{}:{}",
                reason, comp_ref, pad_num, copper.kind, old_net
            );
            if seen_stale_keys.insert(key) {
                let detail = match *reason {
                    "pad-net-changed" => {
                        if new_net.is_empty() {
                            format!(
                                "Stale {} on net '{}' touching {}.{} at ({:.2}, {:.2}) (pad is now unconnected)",
                                copper.kind, old_net, comp_ref, pad_num, px, py
                            )
                        } else {
                            format!(
                                "Stale {} on net '{}' touching {}.{} at ({:.2}, {:.2}) (pad net changed to '{}')",
                                copper.kind, old_net, comp_ref, pad_num, px, py, new_net
                            )
                        }
                    }
                    "footprint-replaced" => format!(
                        "Existing {} on net '{}' near {}.{} at ({:.2}, {:.2}) requires review after footprint replacement",
                        copper.kind, old_net, comp_ref, pad_num, px, py
                    ),
                    _ => format!(
                        "Stale {} on net '{}' touching removed component {}.{} at ({:.2}, {:.2})",
                        copper.kind, old_net, comp_ref, pad_num, px, py
                    ),
                };
                stale_connections.push(StaleConnection {
                    reason: (*reason).into(),
                    item_kind: copper.kind.into(),
                    net: old_net.clone(),
                    component_ref: Some(comp_ref.clone()),
                    pad: Some(pad_num.clone()),
                    layer: copper.layer.clone(),
                    x_mm: Some(round4(*px)),
                    y_mm: Some(round4(*py)),
                    message: detail,
                });
            }
        }
    }

    added.sort_by(|a, b| a.refdes.cmp(&b.refdes).then_with(|| a.path.cmp(&b.path)));
    replaced.sort_by(|a, b| a.refdes.cmp(&b.refdes).then_with(|| a.path.cmp(&b.path)));
    updated.sort_by(|a, b| a.refdes.cmp(&b.refdes).then_with(|| a.path.cmp(&b.path)));
    removed.sort_by(|a, b| a.refdes.cmp(&b.refdes).then_with(|| a.uuid.cmp(&b.uuid)));

    let changed = created_board
        || !added.is_empty()
        || !replaced.is_empty()
        || !updated.is_empty()
        || !removed.is_empty()
        || net_table_changed;

    let board_content = if changed {
        Some(format_sexpr(&board))
    } else {
        None
    };

    SyncOutput {
        plan: SyncPlan {
            board_path: board_path_display.to_string(),
            dry_run,
            created_board,
            changed,
            written: !dry_run && changed,
            added,
            replaced,
            updated,
            removed,
            nets_added,
            nets_removed,
            stale_connections,
            errors,
        },
        board_content,
    }
}

/// Format a human-readable summary of a `SyncPlan` for terminal/agent output.
pub fn format_sync_plan_text(plan: &SyncPlan) -> String {
    let mut out = String::new();
    let mode_tag = if plan.dry_run { " (dry-run preview)" } else { "" };
    out.push_str(&format!("Board sync{}: {}\n", mode_tag, plan.board_path));

    if !plan.errors.is_empty() {
        out.push_str(&format!("\nErrors ({}) - board was NOT modified:\n", plan.errors.len()));
        for e in &plan.errors {
            out.push_str(&format!("  [{}] {}\n", e.kind, e.message));
        }
        return out;
    }

    if !plan.changed {
        out.push_str("  No changes required; board is already up to date.\n");
        if !plan.stale_connections.is_empty() {
            out.push_str(&format!(
                "  Stale connections requiring review ({}):\n",
                plan.stale_connections.len()
            ));
            for s in &plan.stale_connections {
                out.push_str(&format!("    ! {}\n", s.message));
            }
        }
        return out;
    }

    if plan.created_board {
        out.push_str("  Status: creating new board file\n");
    }
    if !plan.added.is_empty() {
        out.push_str(&format!("  Added ({}):\n", plan.added.len()));
        for c in &plan.added {
            out.push_str(&format!("    + {} [{}] ({})\n", c.refdes, c.footprint, c.uuid));
        }
    }
    if !plan.replaced.is_empty() {
        out.push_str(&format!("  Replaced ({}):\n", plan.replaced.len()));
        for c in &plan.replaced {
            out.push_str(&format!(
                "    ~ {} [{} -> {}]\n",
                c.refdes,
                c.previous_footprint.as_deref().unwrap_or("?"),
                c.footprint
            ));
        }
    }
    if !plan.updated.is_empty() {
        out.push_str(&format!("  Updated ({}):\n", plan.updated.len()));
        for c in &plan.updated {
            let ref_label = if let Some(prev) = &c.previous_refdes {
                format!("{} -> {}", prev, c.refdes)
            } else {
                c.refdes.clone()
            };
            out.push_str(&format!("    * {} ({})\n", ref_label, c.details.join("; ")));
        }
    }
    if !plan.removed.is_empty() {
        out.push_str(&format!("  Removed ({}):\n", plan.removed.len()));
        for c in &plan.removed {
            out.push_str(&format!("    - {} [{}]\n", c.refdes, c.footprint));
        }
    }
    if !plan.nets_added.is_empty() || !plan.nets_removed.is_empty() {
        out.push_str(&format!(
            "  Nets: +{} added, -{} removed\n",
            plan.nets_added.len(),
            plan.nets_removed.len()
        ));
    }
    if !plan.stale_connections.is_empty() {
        out.push_str(&format!(
            "  Stale connections requiring review ({}):\n",
            plan.stale_connections.len()
        ));
        for s in &plan.stale_connections {
            out.push_str(&format!("    ! {}\n", s.message));
        }
    }
    if plan.written {
        out.push_str("  Board updated.\n");
    } else if plan.dry_run {
        out.push_str("  Dry-run complete (no files written).\n");
    }

    out
}

/// Helper to read all net names present in a board (for tests).
pub fn list_board_nets(content: &str) -> Result<BTreeMap<String, usize>, String> {
    let sexpr = parse_sexpr(content)?;
    let (_, _, name_to_code) = read_board_nets(&sexpr);
    Ok(name_to_code.into_iter().collect())
}
