use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PcbPad {
    pub pad_number: String,
    pub net_code: usize,
    pub net_name: String,
    pub pin_type: String,
    #[serde(default)]
    pub local_x: f64,
    #[serde(default)]
    pub local_y: f64,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default)]
    pub layers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PcbFootprint {
    pub footprint: String,
    pub refdes: String,
    pub value: String,
    pub mpn: Option<String>,
    pub dnp: bool,
    pub board_only: bool,
    pub tstamp: String,
    pub path: Option<String>,
    #[serde(default)]
    pub layer: String,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default)]
    pub rotation: f64,
    #[serde(default)]
    pub properties: std::collections::BTreeMap<String, String>,
    pub pads: Vec<PcbPad>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PcbSegment {
    pub start_x: f64,
    pub start_y: f64,
    pub end_x: f64,
    pub end_y: f64,
    pub width: f64,
    pub layer: String,
    pub net_code: usize,
    pub net_name: String,
}

impl PcbSegment {
    pub fn length(&self) -> f64 {
        (self.end_x - self.start_x).hypot(self.end_y - self.start_y)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PcbArc {
    pub start_x: f64,
    pub start_y: f64,
    pub mid_x: f64,
    pub mid_y: f64,
    pub end_x: f64,
    pub end_y: f64,
    pub width: f64,
    pub layer: String,
    pub net_code: usize,
    pub net_name: String,
}

impl PcbArc {
    /// Compute exact circular arc length passing through start -> mid -> end.
    pub fn length(&self) -> f64 {
        let ax = self.start_x;
        let ay = self.start_y;
        let bx = self.mid_x;
        let by = self.mid_y;
        let cx = self.end_x;
        let cy = self.end_y;

        let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
        if d.abs() < 1e-9 {
            return (bx - ax).hypot(by - ay) + (cx - bx).hypot(cy - by);
        }

        let a2 = ax * ax + ay * ay;
        let b2 = bx * bx + by * by;
        let c2 = cx * cx + cy * cy;
        let ux = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d;
        let uy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d;
        let r = (ax - ux).hypot(ay - uy);

        let ang_start = (ay - uy).atan2(ax - ux);
        let ang_mid = (by - uy).atan2(bx - ux);
        let ang_end = (cy - uy).atan2(cx - ux);

        let norm = |a: f64| -> f64 {
            let mut v = a % std::f64::consts::TAU;
            if v < 0.0 {
                v += std::f64::consts::TAU;
            }
            v
        };
        let ccw_end = norm(ang_end - ang_start);
        let ccw_mid = norm(ang_mid - ang_start);
        let sweep = if ccw_mid <= ccw_end {
            ccw_end
        } else {
            std::f64::consts::TAU - ccw_end
        };
        r * sweep
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PcbVia {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub drill: f64,
    pub layers: Vec<String>,
    pub net_code: usize,
    pub net_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PcbBoard {
    pub nets: HashMap<usize, String>, // net_code -> net_name
    pub footprints: Vec<PcbFootprint>,
    #[serde(default = "default_board_thickness")]
    pub board_thickness: f64,
    #[serde(default)]
    pub segments: Vec<PcbSegment>,
    #[serde(default)]
    pub arcs: Vec<PcbArc>,
    #[serde(default)]
    pub vias: Vec<PcbVia>,
}

fn default_board_thickness() -> f64 {
    1.6
}

/// Transform a footprint-local offset `(local_x, local_y)` into absolute board coordinates
/// using KiCad's screen-CCW (Y-down) rotation convention.
pub fn transform_kicad_point(
    fp_x: f64,
    fp_y: f64,
    fp_rot_deg: f64,
    local_x: f64,
    local_y: f64,
) -> (f64, f64) {
    let rad = fp_rot_deg.to_radians();
    let cos = rad.cos();
    let sin = rad.sin();
    (
        fp_x + local_x * cos + local_y * sin,
        fp_y - local_x * sin + local_y * cos,
    )
}

pub struct PcbParser<'a> {
    bytes: &'a [u8],
    cursor: usize,
    parse_copper: bool,
}

impl<'a> PcbParser<'a> {
    pub fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            cursor: 0,
            parse_copper: false,
        }
    }

    pub fn with_geometry(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            cursor: 0,
            parse_copper: true,
        }
    }

    fn skip_whitespace_and_comments(&mut self) {
        while self.cursor < self.bytes.len() {
            let b = self.bytes[self.cursor];
            if b.is_ascii_whitespace() {
                self.cursor += 1;
            } else {
                break;
            }
        }
    }

    fn peek_byte(&self) -> Option<u8> {
        self.bytes.get(self.cursor).copied()
    }

    fn advance_byte(&mut self) -> Option<u8> {
        if self.cursor < self.bytes.len() {
            let b = self.bytes[self.cursor];
            self.cursor += 1;
            Some(b)
        } else {
            None
        }
    }

    fn read_atom(&mut self) -> String {
        self.skip_whitespace_and_comments();
        if self.peek_byte() == Some(b'"') {
            self.advance_byte();
            let mut bytes = Vec::new();
            let mut escape = false;
            while let Some(b) = self.advance_byte() {
                if escape {
                    match b {
                        b'n' => bytes.push(b'\n'),
                        b'r' => bytes.push(b'\r'),
                        b't' => bytes.push(b'\t'),
                        b'\\' => bytes.push(b'\\'),
                        b'"' => bytes.push(b'"'),
                        _ => bytes.push(b),
                    }
                    escape = false;
                } else if b == b'\\' {
                    escape = true;
                } else if b == b'"' {
                    break;
                } else {
                    bytes.push(b);
                }
            }
            String::from_utf8_lossy(&bytes).to_string()
        } else {
            let start = self.cursor;
            while let Some(b) = self.peek_byte() {
                if b.is_ascii_whitespace() || b == b'(' || b == b')' {
                    break;
                }
                self.advance_byte();
            }
            String::from_utf8_lossy(&self.bytes[start..self.cursor]).to_string()
        }
    }

    fn read_list_atoms(&mut self) -> Vec<String> {
        let mut atoms = Vec::new();
        loop {
            self.skip_whitespace_and_comments();
            match self.peek_byte() {
                None => break,
                Some(b')') => {
                    self.advance_byte();
                    break;
                }
                Some(b'(') => {
                    self.advance_byte();
                    self.skip_current_list();
                }
                _ => {
                    atoms.push(self.read_atom());
                }
            }
        }
        atoms
    }

    // Fast skip until the matching closing parenthesis of current node
    fn skip_current_list(&mut self) {
        let mut depth = 1;
        while self.cursor < self.bytes.len() && depth > 0 {
            let b = self.bytes[self.cursor];
            self.cursor += 1;
            if b == b'"' {
                let mut escape = false;
                while self.cursor < self.bytes.len() {
                    let qb = self.bytes[self.cursor];
                    self.cursor += 1;
                    if escape {
                        escape = false;
                    } else if qb == b'\\' {
                        escape = true;
                    } else if qb == b'"' {
                        break;
                    }
                }
            } else if b == b'(' {
                depth += 1;
            } else if b == b')' {
                depth -= 1;
            }
        }
    }

    pub fn parse_board(&mut self) -> Result<PcbBoard, String> {
        self.skip_whitespace_and_comments();
        if self.advance_byte() != Some(b'(') {
            return Err("Expected '(' at start of file".into());
        }
        let root_tag = self.read_atom();
        if root_tag != "kicad_pcb" {
            return Err(format!("Expected 'kicad_pcb', found '{}'", root_tag));
        }

        let mut nets = HashMap::new();
        let mut footprints = Vec::new();
        let mut board_thickness = default_board_thickness();
        let mut segments = Vec::new();
        let mut arcs = Vec::new();
        let mut vias = Vec::new();

        while self.cursor < self.bytes.len() {
            self.skip_whitespace_and_comments();
            if self.peek_byte() == Some(b')') {
                self.advance_byte();
                break;
            }
            if self.peek_byte() != Some(b'(') {
                if self.peek_byte().is_none() {
                    break;
                }
                self.advance_byte();
                continue;
            }

            self.advance_byte(); // consume '('
            let tag = self.read_atom();

            match tag.as_str() {
                "general" => {
                    if let Some(t) = self.parse_general_thickness() {
                        board_thickness = t;
                    }
                }
                "net" => {
                    let first = self.read_atom();
                    self.skip_whitespace_and_comments();
                    if self.peek_byte() == Some(b')') {
                        self.advance_byte();
                        let code = nets.len() + 1;
                        nets.insert(code, first);
                    } else {
                        let name = self.read_atom();
                        self.skip_current_list();
                        if let Ok(code) = first.parse::<usize>() {
                            nets.insert(code, name);
                        }
                    }
                }
                "footprint" | "module" => {
                    let fp = self.parse_footprint(&nets)?;
                    footprints.push(fp);
                }
                "segment" if self.parse_copper => {
                    if let Some(seg) = self.parse_segment(&nets) {
                        segments.push(seg);
                    }
                }
                "arc" if self.parse_copper => {
                    if let Some(arc) = self.parse_arc(&nets) {
                        arcs.push(arc);
                    }
                }
                "via" if self.parse_copper => {
                    if let Some(via) = self.parse_via(&nets) {
                        vias.push(via);
                    }
                }
                _ => {
                    // Fast skip zone, segment, via, arc, graphics, etc.
                    self.skip_current_list();
                }
            }
        }

        // Resolve any copper net names that appeared before (net ...) definitions (rare)
        if self.parse_copper {
            for seg in &mut segments {
                if seg.net_name.is_empty() && seg.net_code != 0 {
                    if let Some(n) = nets.get(&seg.net_code) {
                        seg.net_name = n.clone();
                    }
                }
            }
            for arc in &mut arcs {
                if arc.net_name.is_empty() && arc.net_code != 0 {
                    if let Some(n) = nets.get(&arc.net_code) {
                        arc.net_name = n.clone();
                    }
                }
            }
            for via in &mut vias {
                if via.net_name.is_empty() && via.net_code != 0 {
                    if let Some(n) = nets.get(&via.net_code) {
                        via.net_name = n.clone();
                    }
                }
            }
        }

        Ok(PcbBoard {
            nets,
            footprints,
            board_thickness,
            segments,
            arcs,
            vias,
        })
    }

    fn parse_general_thickness(&mut self) -> Option<f64> {
        let mut thickness = None;
        while self.cursor < self.bytes.len() {
            self.skip_whitespace_and_comments();
            if self.peek_byte() == Some(b')') {
                self.advance_byte();
                break;
            }
            if self.peek_byte() != Some(b'(') {
                self.advance_byte();
                continue;
            }
            self.advance_byte();
            let sub = self.read_atom();
            if sub == "thickness" {
                let val = self.read_atom();
                if let Ok(v) = val.parse::<f64>() {
                    thickness = Some(v);
                }
                self.skip_current_list();
            } else {
                self.skip_current_list();
            }
        }
        thickness
    }

    fn parse_net_ref(&mut self, net_lookup: &HashMap<usize, String>) -> (usize, String) {
        let first = self.read_atom();
        self.skip_whitespace_and_comments();
        if self.peek_byte() == Some(b')') {
            self.advance_byte();
            if let Ok(c) = first.parse::<usize>() {
                let name = net_lookup.get(&c).cloned().unwrap_or_default();
                (c, name)
            } else {
                (0, first)
            }
        } else {
            let n = self.read_atom();
            self.skip_current_list();
            let code = first.parse::<usize>().unwrap_or(0);
            let name = if n.is_empty() {
                net_lookup.get(&code).cloned().unwrap_or_default()
            } else {
                n
            };
            (code, name)
        }
    }

    fn parse_segment(&mut self, net_lookup: &HashMap<usize, String>) -> Option<PcbSegment> {
        let mut start_x = 0.0;
        let mut start_y = 0.0;
        let mut end_x = 0.0;
        let mut end_y = 0.0;
        let mut width = 0.0;
        let mut layer = String::new();
        let mut net_code = 0;
        let mut net_name = String::new();
        let mut has_start = false;
        let mut has_end = false;

        while self.cursor < self.bytes.len() {
            self.skip_whitespace_and_comments();
            if self.peek_byte() == Some(b')') {
                self.advance_byte();
                break;
            }
            if self.peek_byte() != Some(b'(') {
                self.advance_byte();
                continue;
            }
            self.advance_byte();
            let sub = self.read_atom();
            match sub.as_str() {
                "start" => {
                    let atoms = self.read_list_atoms();
                    if atoms.len() >= 2 {
                        if let (Ok(x), Ok(y)) = (atoms[0].parse::<f64>(), atoms[1].parse::<f64>()) {
                            start_x = x;
                            start_y = y;
                            has_start = true;
                        }
                    }
                }
                "end" => {
                    let atoms = self.read_list_atoms();
                    if atoms.len() >= 2 {
                        if let (Ok(x), Ok(y)) = (atoms[0].parse::<f64>(), atoms[1].parse::<f64>()) {
                            end_x = x;
                            end_y = y;
                            has_end = true;
                        }
                    }
                }
                "width" => {
                    let w = self.read_atom();
                    width = w.parse::<f64>().unwrap_or(0.0);
                    self.skip_current_list();
                }
                "layer" => {
                    layer = self.read_atom();
                    self.skip_current_list();
                }
                "net" => {
                    let (c, n) = self.parse_net_ref(net_lookup);
                    net_code = c;
                    net_name = n;
                }
                _ => self.skip_current_list(),
            }
        }

        if has_start && has_end {
            Some(PcbSegment {
                start_x,
                start_y,
                end_x,
                end_y,
                width,
                layer,
                net_code,
                net_name,
            })
        } else {
            None
        }
    }

    fn parse_arc(&mut self, net_lookup: &HashMap<usize, String>) -> Option<PcbArc> {
        let mut start_x = 0.0;
        let mut start_y = 0.0;
        let mut mid_x = 0.0;
        let mut mid_y = 0.0;
        let mut end_x = 0.0;
        let mut end_y = 0.0;
        let mut width = 0.0;
        let mut layer = String::new();
        let mut net_code = 0;
        let mut net_name = String::new();
        let mut has_start = false;
        let mut has_mid = false;
        let mut has_end = false;

        while self.cursor < self.bytes.len() {
            self.skip_whitespace_and_comments();
            if self.peek_byte() == Some(b')') {
                self.advance_byte();
                break;
            }
            if self.peek_byte() != Some(b'(') {
                self.advance_byte();
                continue;
            }
            self.advance_byte();
            let sub = self.read_atom();
            match sub.as_str() {
                "start" => {
                    let atoms = self.read_list_atoms();
                    if atoms.len() >= 2 {
                        if let (Ok(x), Ok(y)) = (atoms[0].parse::<f64>(), atoms[1].parse::<f64>()) {
                            start_x = x;
                            start_y = y;
                            has_start = true;
                        }
                    }
                }
                "mid" => {
                    let atoms = self.read_list_atoms();
                    if atoms.len() >= 2 {
                        if let (Ok(x), Ok(y)) = (atoms[0].parse::<f64>(), atoms[1].parse::<f64>()) {
                            mid_x = x;
                            mid_y = y;
                            has_mid = true;
                        }
                    }
                }
                "end" => {
                    let atoms = self.read_list_atoms();
                    if atoms.len() >= 2 {
                        if let (Ok(x), Ok(y)) = (atoms[0].parse::<f64>(), atoms[1].parse::<f64>()) {
                            end_x = x;
                            end_y = y;
                            has_end = true;
                        }
                    }
                }
                "width" => {
                    let w = self.read_atom();
                    width = w.parse::<f64>().unwrap_or(0.0);
                    self.skip_current_list();
                }
                "layer" => {
                    layer = self.read_atom();
                    self.skip_current_list();
                }
                "net" => {
                    let (c, n) = self.parse_net_ref(net_lookup);
                    net_code = c;
                    net_name = n;
                }
                _ => self.skip_current_list(),
            }
        }

        if has_start && has_mid && has_end {
            Some(PcbArc {
                start_x,
                start_y,
                mid_x,
                mid_y,
                end_x,
                end_y,
                width,
                layer,
                net_code,
                net_name,
            })
        } else {
            None
        }
    }

    fn parse_via(&mut self, net_lookup: &HashMap<usize, String>) -> Option<PcbVia> {
        let mut x = 0.0;
        let mut y = 0.0;
        let mut size = 0.0;
        let mut drill = 0.0;
        let mut layers = Vec::new();
        let mut net_code = 0;
        let mut net_name = String::new();
        let mut has_at = false;

        while self.cursor < self.bytes.len() {
            self.skip_whitespace_and_comments();
            if self.peek_byte() == Some(b')') {
                self.advance_byte();
                break;
            }
            if self.peek_byte() != Some(b'(') {
                self.advance_byte();
                continue;
            }
            self.advance_byte();
            let sub = self.read_atom();
            match sub.as_str() {
                "at" => {
                    let atoms = self.read_list_atoms();
                    if atoms.len() >= 2 {
                        if let (Ok(ax), Ok(ay)) = (atoms[0].parse::<f64>(), atoms[1].parse::<f64>()) {
                            x = ax;
                            y = ay;
                            has_at = true;
                        }
                    }
                }
                "size" => {
                    let s = self.read_atom();
                    size = s.parse::<f64>().unwrap_or(0.0);
                    self.skip_current_list();
                }
                "drill" => {
                    let d = self.read_atom();
                    drill = d.parse::<f64>().unwrap_or(0.0);
                    self.skip_current_list();
                }
                "layers" => {
                    layers = self.read_list_atoms();
                }
                "net" => {
                    let (c, n) = self.parse_net_ref(net_lookup);
                    net_code = c;
                    net_name = n;
                }
                _ => self.skip_current_list(),
            }
        }

        if has_at {
            Some(PcbVia {
                x,
                y,
                size,
                drill,
                layers,
                net_code,
                net_name,
            })
        } else {
            None
        }
    }

    fn parse_footprint(
        &mut self,
        net_lookup: &HashMap<usize, String>,
    ) -> Result<PcbFootprint, String> {
        let fp_name = self.read_atom();
        let mut refdes = String::new();
        let mut value = String::new();
        let mut mpn = None;
        let mut dnp = false;
        let mut board_only = false;
        let mut tstamp = String::new();
        let mut path = None;
        let mut layer = String::from("F.Cu");
        let mut fp_x = 0.0;
        let mut fp_y = 0.0;
        let mut fp_rot = 0.0;
        let mut properties = std::collections::BTreeMap::new();
        let mut pads = Vec::new();

        while self.cursor < self.bytes.len() {
            self.skip_whitespace_and_comments();
            if self.peek_byte() == Some(b')') {
                self.advance_byte();
                break;
            }
            if self.peek_byte() != Some(b'(') {
                self.advance_byte();
                continue;
            }

            self.advance_byte(); // consume '('
            let tag = self.read_atom();

            match tag.as_str() {
                "layer" => {
                    layer = self.read_atom();
                    self.skip_current_list();
                }
                "at" => {
                    let atoms = self.read_list_atoms();
                    if atoms.len() >= 2 {
                        fp_x = atoms[0].parse::<f64>().unwrap_or(0.0);
                        fp_y = atoms[1].parse::<f64>().unwrap_or(0.0);
                    }
                    if atoms.len() >= 3 {
                        fp_rot = atoms[2].parse::<f64>().unwrap_or(0.0);
                    }
                }
                "property" => {
                    let key = self.read_atom();
                    let val = self.read_atom();
                    self.skip_current_list();
                    properties.insert(key.clone(), val.clone());
                    match key.as_str() {
                        "Reference" => refdes = val,
                        "Value" => value = val,
                        "mpn" => mpn = Some(val),
                        "dnp" => dnp = true,
                        _ => {}
                    }
                }
                "fp_text" => {
                    let kind = self.read_atom();
                    let val = self.read_atom();
                    self.skip_current_list();
                    if kind == "reference" && refdes.is_empty() {
                        refdes = val;
                    } else if kind == "value" && value.is_empty() {
                        value = val;
                    }
                }
                "tstamp" => {
                    tstamp = self.read_atom();
                    self.skip_current_list();
                }
                "path" => {
                    path = Some(self.read_atom());
                    self.skip_current_list();
                }
                "attr" => {
                    let attr_tokens = self.read_list_atoms();
                    for a in attr_tokens {
                        if a == "board_only" {
                            board_only = true;
                        } else if a == "dnp" {
                            dnp = true;
                        }
                    }
                }
                "pad" => {
                    let pad_num = self.read_atom();
                    let pin_type = self.read_atom();
                    let mut net_code = 0;
                    let mut net_name = String::new();
                    let mut local_x = 0.0;
                    let mut local_y = 0.0;
                    let mut layers = Vec::new();

                    while self.cursor < self.bytes.len() {
                        self.skip_whitespace_and_comments();
                        if self.peek_byte() == Some(b')') {
                            self.advance_byte();
                            break;
                        }
                        if self.peek_byte() != Some(b'(') {
                            self.advance_byte();
                            continue;
                        }
                        self.advance_byte();
                        let sub_tag = self.read_atom();
                        match sub_tag.as_str() {
                            "net" => {
                                let (c, n) = self.parse_net_ref(net_lookup);
                                net_code = c;
                                net_name = n;
                            }
                            "at" => {
                                let atoms = self.read_list_atoms();
                                if atoms.len() >= 2 {
                                    local_x = atoms[0].parse::<f64>().unwrap_or(0.0);
                                    local_y = atoms[1].parse::<f64>().unwrap_or(0.0);
                                }
                            }
                            "layers" => {
                                layers = self.read_list_atoms();
                            }
                            _ => {
                                self.skip_current_list();
                            }
                        }
                    }

                    pads.push(PcbPad {
                        pad_number: pad_num,
                        net_code,
                        net_name,
                        pin_type,
                        local_x,
                        local_y,
                        x: local_x,
                        y: local_y,
                        layers,
                    });
                }
                _ => {
                    self.skip_current_list();
                }
            }
        }

        if tstamp.is_empty() {
            if let Some(p) = &path {
                tstamp = p.trim_start_matches('/').to_string();
            }
        }

        // Compute global board pad center coordinates from footprint placement & rotation
        for pad in &mut pads {
            let (gx, gy) = transform_kicad_point(fp_x, fp_y, fp_rot, pad.local_x, pad.local_y);
            pad.x = gx;
            pad.y = gy;
            if pad.layers.is_empty() {
                pad.layers.push(layer.clone());
            }
        }

        Ok(PcbFootprint {
            footprint: fp_name,
            refdes,
            value,
            mpn,
            dnp,
            board_only,
            tstamp,
            path,
            layer,
            x: fp_x,
            y: fp_y,
            rotation: fp_rot,
            properties,
            pads,
        })
    }
}

pub fn parse_kicad_pcb(content: &str) -> Result<PcbBoard, String> {
    let mut parser = PcbParser::new(content);
    parser.parse_board()
}

pub fn parse_kicad_pcb_with_geometry(content: &str) -> Result<PcbBoard, String> {
    let mut parser = PcbParser::with_geometry(content);
    parser.parse_board()
}
