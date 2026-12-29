//! Full S-expression AST, parser, and deterministic serializer for KiCad PCB and footprint files.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SExpr {
    Atom(String),
    Str(String),
    List(Vec<SExpr>),
}

impl SExpr {
    pub fn atom(s: impl Into<String>) -> Self {
        Self::Atom(s.into())
    }

    pub fn str(s: impl Into<String>) -> Self {
        Self::Str(s.into())
    }

    pub fn list(items: Vec<SExpr>) -> Self {
        Self::List(items)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Atom(s) | Self::Str(s) => Some(s.as_str()),
            Self::List(_) => None,
        }
    }

    pub fn as_list(&self) -> Option<&[SExpr]> {
        match self {
            Self::List(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn as_list_mut(&mut self) -> Option<&mut Vec<SExpr>> {
        match self {
            Self::List(v) => Some(v),
            _ => None,
        }
    }

    pub fn tag(&self) -> Option<&str> {
        self.as_list()?.first()?.as_str()
    }

    pub fn find_child(&self, tag: &str) -> Option<&SExpr> {
        self.as_list()?
            .iter()
            .skip(1)
            .find(|c| c.tag() == Some(tag))
    }

    pub fn find_child_mut(&mut self, tag: &str) -> Option<&mut SExpr> {
        self.as_list_mut()?
            .iter_mut()
            .skip(1)
            .find(|c| c.tag() == Some(tag))
    }

    pub fn find_children(&self, tag: &str) -> Vec<&SExpr> {
        self.as_list()
            .map(|items| {
                items
                    .iter()
                    .skip(1)
                    .filter(|c| c.tag() == Some(tag))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn remove_children(&mut self, tag: &str) -> bool {
        if let Some(items) = self.as_list_mut() {
            let before = items.len();
            let mut idx = 0;
            items.retain(|c| {
                let keep = idx == 0 || c.tag() != Some(tag);
                idx += 1;
                keep
            });
            items.len() != before
        } else {
            false
        }
    }
}

pub fn parse_sexpr(input: &str) -> Result<SExpr, String> {
    let bytes = input.as_bytes();
    let mut cursor = 0;
    skip_ws(bytes, &mut cursor);
    let node = parse_node(bytes, &mut cursor)?;
    skip_ws(bytes, &mut cursor);
    if cursor < bytes.len() {
        return Err(format!("Unexpected trailing content at byte {}", cursor));
    }
    Ok(node)
}

fn skip_ws(bytes: &[u8], cursor: &mut usize) {
    while *cursor < bytes.len() && bytes[*cursor].is_ascii_whitespace() {
        *cursor += 1;
    }
}

fn parse_node(bytes: &[u8], cursor: &mut usize) -> Result<SExpr, String> {
    skip_ws(bytes, cursor);
    if *cursor >= bytes.len() {
        return Err("Unexpected end of input".into());
    }
    match bytes[*cursor] {
        b'(' => {
            *cursor += 1;
            let mut items = Vec::new();
            loop {
                skip_ws(bytes, cursor);
                if *cursor >= bytes.len() {
                    return Err("Unterminated S-expression list".into());
                }
                if bytes[*cursor] == b')' {
                    *cursor += 1;
                    break;
                }
                items.push(parse_node(bytes, cursor)?);
            }
            Ok(SExpr::List(items))
        }
        b')' => Err(format!("Unexpected ')' at byte {}", *cursor)),
        b'"' => {
            *cursor += 1;
            let mut buf = Vec::new();
            let mut closed = false;
            while *cursor < bytes.len() {
                let b = bytes[*cursor];
                *cursor += 1;
                if b == b'\\' {
                    if *cursor >= bytes.len() {
                        return Err("Unterminated escape sequence in string".into());
                    }
                    let esc = bytes[*cursor];
                    *cursor += 1;
                    match esc {
                        b'n' => buf.push(b'\n'),
                        b'r' => buf.push(b'\r'),
                        b't' => buf.push(b'\t'),
                        b'\\' => buf.push(b'\\'),
                        b'"' => buf.push(b'"'),
                        other => buf.push(other),
                    }
                } else if b == b'"' {
                    closed = true;
                    break;
                } else {
                    buf.push(b);
                }
            }
            if !closed {
                return Err("Unterminated string literal".into());
            }
            String::from_utf8(buf)
                .map(SExpr::Str)
                .map_err(|e| format!("Invalid UTF-8 in string: {}", e))
        }
        _ => {
            let start = *cursor;
            while *cursor < bytes.len()
                && !bytes[*cursor].is_ascii_whitespace()
                && bytes[*cursor] != b'('
                && bytes[*cursor] != b')'
            {
                *cursor += 1;
            }
            let s = std::str::from_utf8(&bytes[start..*cursor])
                .map_err(|e| format!("Invalid UTF-8 in atom: {}", e))?;
            Ok(SExpr::Atom(s.to_string()))
        }
    }
}

fn escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn is_multiline_tag(tag: Option<&str>) -> bool {
    matches!(
        tag,
        Some(
            "kicad_pcb"
                | "general"
                | "layers"
                | "setup"
                | "footprint"
                | "module"
                | "zone"
                | "polygon"
                | "filled_polygon"
                | "pts"
                | "gr_poly"
                | "fp_poly"
                | "group"
                | "dimension"
        )
    )
}

fn write_inline(node: &SExpr, out: &mut String) {
    match node {
        SExpr::Atom(s) => out.push_str(s),
        SExpr::Str(s) => out.push_str(&escape_str(s)),
        SExpr::List(items) => {
            out.push('(');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                write_inline(item, out);
            }
            out.push(')');
        }
    }
}

fn write_pretty(node: &SExpr, indent: usize, out: &mut String) {
    match node {
        SExpr::Atom(s) => out.push_str(s),
        SExpr::Str(s) => out.push_str(&escape_str(s)),
        SExpr::List(items) => {
            let tag = items.first().and_then(|n| n.as_str());
            let has_nested_list = items.iter().skip(1).any(|c| matches!(c, SExpr::List(_)));
            if !is_multiline_tag(tag) || !has_nested_list {
                write_inline(node, out);
                return;
            }

            out.push('(');
            if let Some(first) = items.first() {
                write_inline(first, out);
            }

            // Keep leading scalar header arguments (like footprint name or kicad_pcb version/generator) inline
            let mut idx = 1;
            while idx < items.len() {
                let keep_inline = match &items[idx] {
                    SExpr::Atom(_) | SExpr::Str(_) => true,
                    SExpr::List(sub) => {
                        let stag = sub.first().and_then(|n| n.as_str());
                        (tag == Some("kicad_pcb")
                            && matches!(stag, Some("version" | "generator" | "generator_version")))
                            || (matches!(tag, Some("footprint" | "module"))
                                && stag == Some("layer"))
                    }
                };
                if keep_inline {
                    out.push(' ');
                    write_inline(&items[idx], out);
                    idx += 1;
                } else {
                    break;
                }
            }

            let child_indent = indent + 2;
            let pad = " ".repeat(child_indent);
            for child in &items[idx..] {
                out.push('\n');
                out.push_str(&pad);
                write_pretty(child, child_indent, out);
            }

            out.push('\n');
            out.push_str(&" ".repeat(indent));
            out.push(')');
        }
    }
}

pub fn format_sexpr(node: &SExpr) -> String {
    let mut out = String::new();
    write_pretty(node, 0, &mut out);
    out.push('\n');
    out
}
