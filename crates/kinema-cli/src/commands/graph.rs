use super::common::{
    format_report, load_source_files, resolve_project_sources_with_diagnostics,
};
use super::CommandResult;
use kinema_elab::{elaborate_sources, FlatNetlistIR};
use kinema_lint::diagnostic::LintReport;
use kinema_syntax::ast::{Expr, Instance, Item, ModuleDef, RefExpr, RefIndex, SourceFile};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct GraphOptions {
    pub flat: bool,
    pub module: Option<String>,
    pub out_dir: Option<PathBuf>,
    pub power_symbols: bool,
}

impl Default for GraphOptions {
    fn default() -> Self {
        Self {
            flat: false,
            module: None,
            out_dir: None,
            power_symbols: true,
        }
    }
}

pub fn run_graph(files: &[String], opts: GraphOptions) -> CommandResult {
    let (paths, _, config_diags) = resolve_project_sources_with_diagnostics(files, true);
    let config_errors: Vec<_> = config_diags
        .iter()
        .filter(|d| d.severity == "error")
        .cloned()
        .collect();
    if !config_errors.is_empty() {
        let report = LintReport::from_diagnostics(config_diags);
        let output = format_report(&report, agent_man::RenderMode::Json);
        let data = serde_json::to_value(&report).ok();
        let mut res = CommandResult::error(output);
        res.data = data;
        return res;
    }

    let source_files = match load_source_files(&paths) {
        Ok(f) => f,
        Err(report) => {
            let output = format_report(&report, agent_man::RenderMode::Json);
            let data = serde_json::to_value(&report).ok();
            let mut res = CommandResult::error(output);
            res.data = data;
            return res;
        }
    };

    let ir = match elaborate_sources(&source_files) {
        Ok(ir) => ir,
        Err(e) => return CommandResult::error(format!("Elaboration error: {}\n", e)),
    };

    let module_map = collect_modules(&source_files);

    // If a single source file was specified without --module, infer target module from it
    let inferred_module = if opts.module.is_none() && !opts.flat && opts.out_dir.is_none() {
        infer_module_from_specified_file(files, &paths, &source_files, &ir.top_module)
    } else {
        None
    };

    if let Some(out_dir) = &opts.out_dir {
        if let Err(e) = fs::create_dir_all(out_dir) {
            return CommandResult::error(format!(
                "Failed to create output directory '{}': {}\n",
                out_dir.display(),
                e
            ));
        }

        let target_modules: Vec<&ModuleDef> = if let Some(mod_name) = &opts.module {
            match module_map.get(mod_name.as_str()) {
                Some(&m) if is_hierarchical_module(m) => vec![m],
                Some(_) => {
                    return CommandResult::error(format!(
                        "Module '{}' is a leaf or primitive module and has no internal sheet\n",
                        mod_name
                    ));
                }
                None => {
                    return CommandResult::error(format!("Module '{}' not found\n", mod_name));
                }
            }
        } else {
            let mut mods: Vec<&ModuleDef> = module_map
                .values()
                .copied()
                .filter(|m| is_hierarchical_module(m))
                .collect();
            mods.sort_by(|a, b| {
                let a_top = a.name == ir.top_module;
                let b_top = b.name == ir.top_module;
                b_top.cmp(&a_top).then_with(|| a.name.cmp(&b.name))
            });
            mods
        };

        let mut written = Vec::new();
        for m in target_modules {
            let sheet_json = if opts.flat && m.name == ir.top_module {
                generate_flat_yosys_json(&ir, opts.power_symbols)
            } else {
                generate_module_yosys_json(m, &module_map, opts.power_symbols)
            };
            let out_path = out_dir.join(format!("{}.json", m.name));
            let json_str = format!(
                "{}\n",
                serde_json::to_string_pretty(&sheet_json).unwrap_or_default()
            );
            if let Err(e) = fs::write(&out_path, &json_str) {
                return CommandResult::error(format!(
                    "Failed to write '{}': {}\n",
                    out_path.display(),
                    e
                ));
            }
            written.push(serde_json::json!({
                "module": m.name,
                "path": out_path.display().to_string(),
            }));
        }

        let summary = serde_json::json!({
            "out_dir": out_dir.display().to_string(),
            "modules": written,
        });
        let out_str = format!(
            "{}\n",
            serde_json::to_string_pretty(&summary).unwrap_or_default()
        );
        let mut res = CommandResult::success(out_str);
        res.data = Some(summary);
        return res;
    }

    let yosys_json = if opts.flat {
        generate_flat_yosys_json(&ir, opts.power_symbols)
    } else {
        let target_name = opts
            .module
            .as_deref()
            .or(inferred_module.as_deref())
            .unwrap_or(&ir.top_module);
        match module_map.get(target_name) {
            Some(&m) if is_hierarchical_module(m) => {
                generate_module_yosys_json(m, &module_map, opts.power_symbols)
            }
            Some(_) => {
                return CommandResult::error(format!(
                    "Module '{}' is a leaf or primitive module and has no internal sheet\n",
                    target_name
                ));
            }
            None => {
                return CommandResult::error(format!("Module '{}' not found\n", target_name));
            }
        }
    };

    let json_str = format!(
        "{}\n",
        serde_json::to_string_pretty(&yosys_json).unwrap_or_default()
    );
    let mut res = CommandResult::success(json_str);
    res.data = Some(yosys_json);
    res
}

fn infer_module_from_specified_file(
    specified_files: &[String],
    paths: &[PathBuf],
    source_files: &[SourceFile],
    top_module: &str,
) -> Option<String> {
    let non_empty: Vec<&str> = specified_files
        .iter()
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .collect();
    if non_empty.len() != 1 {
        return None;
    }
    let target_path = PathBuf::from(non_empty[0]);
    let target_canon = target_path.canonicalize().unwrap_or_else(|_| target_path.clone());
    let idx = paths.iter().position(|p| {
        let c = p.canonicalize().unwrap_or_else(|_| p.clone());
        c == target_canon
    })?;
    let sf = source_files.get(idx)?;
    let hier_mods: Vec<&str> = sf
        .modules
        .iter()
        .filter(|m| is_hierarchical_module(m))
        .map(|m| m.name.as_str())
        .collect();
    if hier_mods.contains(&top_module) {
        Some(top_module.to_string())
    } else if hier_mods.len() == 1 {
        Some(hier_mods[0].to_string())
    } else {
        None
    }
}

fn collect_modules<'a>(source_files: &'a [SourceFile]) -> BTreeMap<&'a str, &'a ModuleDef> {
    let mut map = BTreeMap::new();
    for sf in source_files {
        for m in &sf.modules {
            map.insert(m.name.as_str(), m);
        }
    }
    map
}

fn is_hierarchical_module(m: &ModuleDef) -> bool {
    m.name != "join" && !m.items.is_empty()
}

fn analog_symbol_type(prefix: &str, module_name: &str, port_count: usize) -> Option<&'static str> {
    if port_count != 2 {
        return None;
    }
    match prefix {
        "R" => Some("r_v"),
        "C" => Some("c_v"),
        "L" => Some("l_v"),
        "D" => Some("d_v"),
        _ => match module_name {
            "R" => Some("r_v"),
            "C" => Some("c_v"),
            "L" => Some("l_v"),
            "D" | "LED" => Some("d_v"),
            _ => None,
        },
    }
}

fn map_analog_port_names(symbol_type: &str, original_ports: &[&str]) -> Vec<String> {
    if original_ports.len() != 2 {
        return original_ports.iter().map(|s| s.to_string()).collect();
    }
    if symbol_type == "d_v" {
        let p0 = original_ports[0];
        let p1 = original_ports[1];
        if p0.eq_ignore_ascii_case("K") && p1.eq_ignore_ascii_case("A") {
            return vec!["B".to_string(), "A".to_string()];
        }
        if p0.eq_ignore_ascii_case("A") && p1.eq_ignore_ascii_case("K") {
            return vec!["A".to_string(), "B".to_string()];
        }
    }
    if original_ports[0] == "A" && original_ports[1] == "B" {
        return vec!["A".to_string(), "B".to_string()];
    }
    if original_ports[0] == "B" && original_ports[1] == "A" {
        return vec!["B".to_string(), "A".to_string()];
    }
    vec!["A".to_string(), "B".to_string()]
}

fn generate_flat_yosys_json(ir: &FlatNetlistIR, power_symbols: bool) -> serde_json::Value {
    let mut modules = serde_json::Map::new();
    let mut cells = serde_json::Map::new();
    let mut netnames = serde_json::Map::new();

    let mut next_bit: usize = 2;
    let mut net_to_bit: HashMap<String, usize> = HashMap::new();
    let mut pad_to_net: HashMap<(String, String), String> = HashMap::new();
    let mut power_nets: HashSet<String> = HashSet::new();

    for net in &ir.nets {
        let mut is_pwr = is_power_net_name(&net.name);
        for pad in &net.pads {
            if pad.etype == "power_in" || pad.etype == "power_out" {
                is_pwr = true;
            }
            pad_to_net.insert(
                (pad.component_ref.clone(), pad.port_name.clone()),
                net.name.clone(),
            );
        }
        if power_symbols && is_pwr {
            power_nets.insert(net.name.clone());
        } else {
            let bit_id = next_bit;
            next_bit += 1;
            net_to_bit.insert(net.name.clone(), bit_id);
            netnames.insert(
                net.name.clone(),
                serde_json::json!({
                    "hide_name": 0,
                    "bits": [bit_id],
                    "attributes": {}
                }),
            );
        }
    }

    let mut power_sym_counts: HashMap<String, usize> = HashMap::new();

    for comp in &ir.components {
        let mut conn = serde_json::Map::new();
        let mut port_dirs = serde_json::Map::new();

        let analog_type = analog_symbol_type(&comp.prefix, &comp.module_name, comp.pads.len());
        let orig_port_names: Vec<&str> = comp.pads.iter().map(|p| p.port_name.as_str()).collect();
        let emitted_port_names: Vec<String> = if let Some(sym) = analog_type {
            map_analog_port_names(sym, &orig_port_names)
        } else {
            orig_port_names.iter().map(|s| s.to_string()).collect()
        };

        for (pad, emitted_port) in comp.pads.iter().zip(emitted_port_names.into_iter()) {
            let dir = etype_to_port_direction(&pad.etype);
            port_dirs.insert(emitted_port.clone(), serde_json::json!(dir));

            if let Some(net_name) = pad_to_net.get(&(comp.refdes.clone(), pad.port_name.clone())) {
                if power_nets.contains(net_name) {
                    let bit_id = emit_power_symbol(
                        net_name,
                        dir,
                        &mut next_bit,
                        &mut power_sym_counts,
                        &mut cells,
                        &mut netnames,
                    );
                    conn.insert(emitted_port, serde_json::json!([bit_id]));
                } else if let Some(&bit_id) = net_to_bit.get(net_name) {
                    conn.insert(emitted_port, serde_json::json!([bit_id]));
                } else {
                    conn.insert(emitted_port, serde_json::json!([]));
                }
            } else {
                conn.insert(emitted_port, serde_json::json!([]));
            }
        }

        let display_val = comp
            .value
            .as_deref()
            .or(comp.mpn.as_deref())
            .unwrap_or(&comp.module_name);

        let mut attrs = serde_json::Map::new();
        attrs.insert("ref".into(), serde_json::json!(comp.refdes));
        attrs.insert("value".into(), serde_json::json!(display_val));
        attrs.insert("module".into(), serde_json::json!(comp.module_name));

        let mut cell_obj = serde_json::Map::new();
        cell_obj.insert(
            "type".into(),
            serde_json::json!(analog_type.unwrap_or(&comp.module_name)),
        );
        cell_obj.insert("port_directions".into(), serde_json::Value::Object(port_dirs));
        cell_obj.insert("connections".into(), serde_json::Value::Object(conn));
        cell_obj.insert("attributes".into(), serde_json::Value::Object(attrs));
        cells.insert(comp.refdes.clone(), serde_json::Value::Object(cell_obj));
    }

    modules.insert(
        ir.top_module.clone(),
        serde_json::json!({
            "cells": cells,
            "netnames": netnames
        }),
    );

    serde_json::json!({
        "creator": "kinema",
        "modules": modules
    })
}

fn resolve_instance_value(inst: &Instance, target: Option<&ModuleDef>) -> Option<String> {
    let inst_param_val = inst
        .param_overrides
        .iter()
        .find(|p| p.name == "value")
        .map(|p| p.value.clone())
        .filter(|v| !v.is_empty());
    let inst_attr_val = inst
        .attrs
        .iter()
        .find(|a| a.key == "value")
        .and_then(|a| a.value.clone())
        .filter(|v| !v.is_empty());
    let leaf_param_val = target.and_then(|t| {
        t.params
            .iter()
            .find(|p| p.name == "value")
            .map(|p| p.value.clone())
            .filter(|v| !v.is_empty())
    });
    let leaf_attr_val = target.and_then(|t| {
        t.attrs
            .iter()
            .find(|a| a.key == "value")
            .and_then(|a| a.value.clone())
            .filter(|v| !v.is_empty())
    });
    let inst_mpn = inst
        .attrs
        .iter()
        .find(|a| a.key == "mpn")
        .and_then(|a| a.value.clone())
        .filter(|v| !v.is_empty());
    let leaf_mpn = target.and_then(|t| {
        t.attrs
            .iter()
            .find(|a| a.key == "mpn")
            .and_then(|a| a.value.clone())
            .filter(|v| !v.is_empty())
    });

    inst_param_val
        .or(inst_attr_val)
        .or(leaf_param_val)
        .or(leaf_attr_val)
        .or(inst_mpn)
        .or(leaf_mpn)
}

fn generate_module_yosys_json(
    module: &ModuleDef,
    module_map: &BTreeMap<&str, &ModuleDef>,
    power_symbols: bool,
) -> serde_json::Value {
    // 1. Collect declared wire/port widths for bus bit expansion
    let mut bus_widths: HashMap<String, (u32, u32)> = HashMap::new();
    for port in &module.ports {
        if let Some(r) = &port.range {
            bus_widths.insert(port.name.clone(), (r.msb, r.lsb));
        }
    }
    for item in &module.items {
        if let Item::Wire(w) = item {
            if let Some(r) = &w.range {
                bus_widths.insert(w.name.clone(), (r.msb, r.lsb));
            }
        }
    }

    // 2. Resolve join instances via union-find (parent P wins as canonical name)
    let mut join_parent: HashMap<String, String> = HashMap::new();
    for item in &module.items {
        if let Item::Instance(inst) = item {
            if inst.module_name == "join" {
                let p_expr = inst
                    .connections
                    .iter()
                    .find(|c| c.port_name == "P")
                    .and_then(|c| c.expr.as_ref());
                let c_expr = inst
                    .connections
                    .iter()
                    .find(|c| c.port_name == "C")
                    .and_then(|c| c.expr.as_ref());
                if let (Some(pe), Some(ce)) = (p_expr, c_expr) {
                    let p_bits = expand_expr_bits(pe, &bus_widths);
                    let c_bits = expand_expr_bits(ce, &bus_widths);
                    for (pb, cb) in p_bits.into_iter().zip(c_bits.into_iter()) {
                        let root_p = resolve_join(&join_parent, &pb);
                        let root_c = resolve_join(&join_parent, &cb);
                        if root_p != root_c {
                            join_parent.insert(root_c, root_p);
                        }
                    }
                }
            }
        }
    }

    // 3. Identify power/ground nets in this module
    let mut power_nets: HashSet<String> = HashSet::new();
    if power_symbols {
        for port in &module.ports {
            let port_etype = port
                .attrs
                .iter()
                .find(|a| a.key == "etype")
                .and_then(|a| a.value.as_deref())
                .unwrap_or("");
            let is_pwr_port = port_etype == "power_in"
                || port_etype == "power_out"
                || is_power_net_name(&port.name);
            if is_pwr_port {
                for bit in expand_signal_bits(&port.name, port.range.as_ref().map(|r| (r.msb, r.lsb)))
                {
                    power_nets.insert(resolve_join(&join_parent, &bit));
                }
            }
        }
        for item in &module.items {
            match item {
                Item::Wire(w) => {
                    if is_power_net_name(&w.name) {
                        for bit in
                            expand_signal_bits(&w.name, w.range.as_ref().map(|r| (r.msb, r.lsb)))
                        {
                            power_nets.insert(resolve_join(&join_parent, &bit));
                        }
                    }
                }
                Item::Instance(inst) if inst.module_name != "join" => {
                    let target = module_map.get(inst.module_name.as_str()).copied();
                    for conn in &inst.connections {
                        let etype = target
                            .and_then(|t| t.ports.iter().find(|p| p.name == conn.port_name))
                            .and_then(|p| {
                                p.attrs
                                    .iter()
                                    .find(|a| a.key == "etype")
                                    .and_then(|a| a.value.as_deref())
                            })
                            .unwrap_or("");
                        if let Some(expr) = &conn.expr {
                            for bit in expand_expr_bits(expr, &bus_widths) {
                                let canon = resolve_join(&join_parent, &bit);
                                if etype == "power_in"
                                    || etype == "power_out"
                                    || is_power_net_name(&canon)
                                {
                                    power_nets.insert(canon);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // 4. Build ports, cells, and netnames
    let mut next_bit: usize = 2;
    let mut net_to_bit: HashMap<String, usize> = HashMap::new();
    let mut ports_json = serde_json::Map::new();
    let mut cells = serde_json::Map::new();
    let mut netnames = serde_json::Map::new();
    let mut power_sym_counts: HashMap<String, usize> = HashMap::new();

    // Module ports
    for port in &module.ports {
        let port_etype = port
            .attrs
            .iter()
            .find(|a| a.key == "etype")
            .and_then(|a| a.value.as_deref())
            .unwrap_or("input");
        let dir = etype_to_port_direction(port_etype);
        let bits_names = expand_signal_bits(&port.name, port.range.as_ref().map(|r| (r.msb, r.lsb)));
        let mut port_bits = Vec::new();
        for bit_name in bits_names {
            let canon = resolve_join(&join_parent, &bit_name);
            if power_nets.contains(&canon) {
                // Keep the module port itself as an independent interface pin
                let b = next_bit;
                next_bit += 1;
                port_bits.push(b);
            } else {
                let b = alloc_net_bit(&canon, &mut next_bit, &mut net_to_bit, &mut netnames);
                port_bits.push(b);
            }
        }
        ports_json.insert(
            port.name.clone(),
            serde_json::json!({
                "direction": dir,
                "bits": port_bits,
            }),
        );
    }

    // Instances (leaf components and hierarchical child modules)
    for item in &module.items {
        let Item::Instance(inst) = item else {
            continue;
        };
        if inst.module_name == "join" {
            continue;
        }

        let target = module_map.get(inst.module_name.as_str()).copied();
        let is_leaf = target.is_some_and(|t| t.items.is_empty());
        let prefix = target
            .and_then(|t| {
                t.attrs
                    .iter()
                    .find(|a| a.key == "prefix")
                    .and_then(|a| a.value.as_deref())
            })
            .unwrap_or("");

        let analog_type = if is_leaf {
            analog_symbol_type(prefix, &inst.module_name, inst.connections.len())
        } else {
            None
        };

        let orig_port_names: Vec<&str> = inst
            .connections
            .iter()
            .map(|c| c.port_name.as_str())
            .collect();
        let emitted_port_names: Vec<String> = if let Some(sym) = analog_type {
            map_analog_port_names(sym, &orig_port_names)
        } else {
            orig_port_names.iter().map(|s| s.to_string()).collect()
        };

        let cell_name = inst
            .attrs
            .iter()
            .find(|a| a.key == "ref")
            .and_then(|a| a.value.clone())
            .unwrap_or_else(|| inst.instance_name.clone());

        let mut conn_map = serde_json::Map::new();
        let mut port_dirs = serde_json::Map::new();

        for (conn, emitted_port) in inst.connections.iter().zip(emitted_port_names.into_iter()) {
            let etype = target
                .and_then(|t| t.ports.iter().find(|p| p.name == conn.port_name))
                .and_then(|p| {
                    p.attrs
                        .iter()
                        .find(|a| a.key == "etype")
                        .and_then(|a| a.value.as_deref())
                })
                .unwrap_or("input");
            let dir = etype_to_port_direction(etype);
            port_dirs.insert(emitted_port.clone(), serde_json::json!(dir));

            let mut bit_ids = Vec::new();
            if let Some(expr) = &conn.expr {
                for bit_name in expand_expr_bits(expr, &bus_widths) {
                    let canon = resolve_join(&join_parent, &bit_name);
                    if power_nets.contains(&canon) {
                        let b = emit_power_symbol(
                            &canon,
                            dir,
                            &mut next_bit,
                            &mut power_sym_counts,
                            &mut cells,
                            &mut netnames,
                        );
                        bit_ids.push(b);
                    } else {
                        let b = alloc_net_bit(&canon, &mut next_bit, &mut net_to_bit, &mut netnames);
                        bit_ids.push(b);
                    }
                }
            }
            conn_map.insert(emitted_port, serde_json::json!(bit_ids));
        }

        let mut attrs = serde_json::Map::new();
        attrs.insert("ref".into(), serde_json::json!(cell_name));
        attrs.insert("module".into(), serde_json::json!(inst.module_name));
        if is_leaf {
            let resolved_val = resolve_instance_value(inst, target)
                .unwrap_or_else(|| inst.module_name.clone());
            attrs.insert("value".into(), serde_json::json!(resolved_val));
        }

        let mut cell_obj = serde_json::Map::new();
        cell_obj.insert(
            "type".into(),
            serde_json::json!(analog_type.unwrap_or(&inst.module_name)),
        );
        cell_obj.insert("port_directions".into(), serde_json::Value::Object(port_dirs));
        cell_obj.insert("connections".into(), serde_json::Value::Object(conn_map));
        cell_obj.insert("attributes".into(), serde_json::Value::Object(attrs));
        cells.insert(cell_name, serde_json::Value::Object(cell_obj));
    }

    let mut mod_obj = serde_json::Map::new();
    if !ports_json.is_empty() {
        mod_obj.insert("ports".into(), serde_json::Value::Object(ports_json));
    }
    mod_obj.insert("cells".into(), serde_json::Value::Object(cells));
    mod_obj.insert("netnames".into(), serde_json::Value::Object(netnames));

    let mut modules = serde_json::Map::new();
    modules.insert(module.name.clone(), serde_json::Value::Object(mod_obj));

    serde_json::json!({
        "creator": "kinema",
        "modules": modules
    })
}

fn alloc_net_bit(
    net_name: &str,
    next_bit: &mut usize,
    net_to_bit: &mut HashMap<String, usize>,
    netnames: &mut serde_json::Map<String, serde_json::Value>,
) -> usize {
    if let Some(&b) = net_to_bit.get(net_name) {
        return b;
    }
    let b = *next_bit;
    *next_bit += 1;
    net_to_bit.insert(net_name.to_string(), b);
    netnames.insert(
        net_name.to_string(),
        serde_json::json!({
            "hide_name": 0,
            "bits": [b],
            "attributes": {}
        }),
    );
    b
}

fn emit_power_symbol(
    net_name: &str,
    pin_dir: &str,
    next_bit: &mut usize,
    power_sym_counts: &mut HashMap<String, usize>,
    cells: &mut serde_json::Map<String, serde_json::Value>,
    netnames: &mut serde_json::Map<String, serde_json::Value>,
) -> usize {
    let bit_id = *next_bit;
    *next_bit += 1;

    let count = power_sym_counts.entry(net_name.to_string()).or_insert(0);
    *count += 1;
    let sym_cell_name = format!("{}#{}", net_name, *count);
    let sym_type = if is_ground_net_name(net_name) {
        "gnd"
    } else {
        "vcc"
    };
    let sym_dir = if pin_dir == "output" { "input" } else { "output" };

    cells.insert(
        sym_cell_name.clone(),
        serde_json::json!({
            "type": sym_type,
            "hide_name": 0,
            "port_directions": { "A": sym_dir },
            "connections": { "A": [bit_id] },
            "attributes": {
                "ref": net_name,
                "value": net_name,
                "net": net_name,
                "power_symbol": 1
            }
        }),
    );
    netnames.insert(
        sym_cell_name,
        serde_json::json!({
            "hide_name": 1,
            "bits": [bit_id],
            "attributes": {}
        }),
    );

    bit_id
}

fn resolve_join(join_parent: &HashMap<String, String>, name: &str) -> String {
    let mut curr = name.to_string();
    let mut visited = HashSet::new();
    while let Some(p) = join_parent.get(&curr) {
        if !visited.insert(curr.clone()) {
            break;
        }
        curr = p.clone();
    }
    curr
}

fn expand_signal_bits(name: &str, range: Option<(u32, u32)>) -> Vec<String> {
    if let Some((msb, lsb)) = range {
        (lsb..=msb).map(|i| format!("{}[{}]", name, i)).collect()
    } else {
        vec![name.to_string()]
    }
}

fn expand_ref_bits(r: &RefExpr, bus_widths: &HashMap<String, (u32, u32)>) -> Vec<String> {
    match &r.index {
        Some(RefIndex::Single(idx)) => vec![format!("{}[{}]", r.ident, idx)],
        Some(RefIndex::Range(msb, lsb)) => {
            (*lsb..=*msb).map(|i| format!("{}[{}]", r.ident, i)).collect()
        }
        None => expand_signal_bits(&r.ident, bus_widths.get(&r.ident).copied()),
    }
}

fn expand_expr_bits(expr: &Expr, bus_widths: &HashMap<String, (u32, u32)>) -> Vec<String> {
    match expr {
        Expr::Ref(r) => expand_ref_bits(r, bus_widths),
        Expr::Concat(refs) => refs
            .iter()
            .flat_map(|r| expand_ref_bits(r, bus_widths))
            .collect(),
    }
}

fn is_ground_net_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "GND" | "AGND" | "DGND" | "PGND" | "VSS" | "AVSS" | "DVSS"
    ) || upper.starts_with("GND_")
        || upper.starts_with("VSS_")
}

fn is_power_net_name(name: &str) -> bool {
    if is_ground_net_name(name) {
        return true;
    }
    let upper = name.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "VCC"
            | "VDD"
            | "AVDD"
            | "DVDD"
            | "VBUS"
            | "VBAT"
            | "VIN"
            | "VOUT"
            | "3V3"
            | "5V"
            | "1V8"
            | "12V"
            | "V3V3"
            | "V5V"
            | "V1V8"
    ) || upper.starts_with("VCC_")
        || upper.starts_with("VDD_")
        || upper.starts_with("3V3_")
        || upper.starts_with("5V_")
        || upper.starts_with("1V8_")
        || upper.starts_with("12V_")
        || upper.starts_with("PWR_")
}

fn etype_to_port_direction(etype: &str) -> &'static str {
    match etype {
        "output"
        | "power_out"
        | "tri_state"
        | "open_collector"
        | "open_emitter"
        | "bidirectional" => "output",
        _ => "input",
    }
}
