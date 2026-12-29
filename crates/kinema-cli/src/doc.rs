use agent_man::{DocEngine, DocPage, RenderMode};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub fn build_doc_engine() -> DocEngine {
    let mut engine = DocEngine::new("kinema")
        .with_version(env!("CARGO_PKG_VERSION"))
        .with_subcommands("guide", "explain");

    let pages: &[(&str, &str)] = &include!(concat!(env!("OUT_DIR"), "/agent_man_pages.rs"));
    engine.add_pages(pages.iter().copied());

    engine
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicSuggestion {
    pub id: String,
    pub title: String,
    pub category: String,
    pub summary: String,
    pub command: String,
    pub score: usize,
    pub matched_terms: Vec<String>,
}

const STOP_WORDS: &[&str] = &[
    "a", "an", "the", "to", "of", "for", "in", "on", "with", "how", "do", "does", "i", "me", "my",
    "this", "that", "these", "those", "project", "show", "can", "is", "are", "be", "and", "or",
    "when", "from", "by", "using", "use", "into", "at", "about", "what", "where", "get", "run",
    "want", "need", "find", "make", "give", "please", "kinema", "completely", "totally", "very",
    "really", "just", "only", "some", "any", "all",
];

fn normalize_stem(token: &str) -> String {
    let t = token.to_ascii_lowercase();
    if t.len() <= 3 {
        return t;
    }
    if let Some(base) = t.strip_suffix("ization") {
        if base.len() >= 3 {
            return base.to_string();
        }
    }
    if let Some(base) = t.strip_suffix("ing") {
        if base.len() >= 3 {
            return base.to_string();
        }
    }
    if let Some(base) = t.strip_suffix("ment") {
        if base.len() >= 3 {
            return base.to_string();
        }
    }
    if let Some(base) = t.strip_suffix("ies") {
        if base.len() >= 2 {
            return format!("{}y", base);
        }
    }
    if let Some(base) = t.strip_suffix("es") {
        if base.len() >= 3 && (base.ends_with('s') || base.ends_with('x') || base.ends_with('z') || base.ends_with("ch") || base.ends_with("sh")) {
            return base.to_string();
        }
    }
    if let Some(base) = t.strip_suffix("ed") {
        if base.len() >= 3 {
            return base.to_string();
        }
    }
    if let Some(base) = t.strip_suffix('s') {
        if base.len() >= 3 && !base.ends_with('s') {
            return base.to_string();
        }
    }
    if let Some(base) = t.strip_suffix('e') {
        if base.len() >= 4 && !base.ends_with('e') {
            return base.to_string();
        }
    }
    t
}

fn tokenize_text(text: &str, filter_stops: bool) -> Vec<String> {
    let mut raw_tokens = Vec::new();
    let lower = text.to_ascii_lowercase();

    // Split on whitespace and punctuation, while also splitting hyphen/underscore compounds
    for part in lower.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_') {
        if part.is_empty() {
            continue;
        }
        if !filter_stops || !STOP_WORDS.contains(&part) {
            raw_tokens.push(part.to_string());
        }
        if part.contains('-') || part.contains('_') {
            for sub in part.split(['-', '_']) {
                if !sub.is_empty() && (!filter_stops || !STOP_WORDS.contains(&sub)) {
                    raw_tokens.push(sub.to_string());
                }
            }
        }
    }

    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for tok in raw_tokens {
        if seen.insert(tok.clone()) {
            result.push(tok);
        }
    }
    result
}

fn synonyms_for(stem: &str) -> &'static [&'static str] {
    match stem {
        "schematic" => &["svg", "graph", "diagram", "netlistsvg", "visual"],
        "svg" => &["schematic", "graph", "diagram", "netlistsvg"],
        "diagram" => &["schematic", "svg", "graph"],
        "graph" => &["schematic", "svg", "netlistsvg"],
        "capacitor" | "cap" => &["bypass", "decoupl", "nearby"],
        "bypass" => &["decoupl", "capacitor", "nearby"],
        "decoupl" => &["bypass", "capacitor", "nearby", "distanc"],
        "plac" => &["nearby", "connection", "identity", "workflow", "distanc"],
        "track" => &["trace", "rout", "identity", "length"],
        "trace" => &["track", "length", "width", "skew"],
        "renam" | "renumber" | "refactor" => &["identity", "uuid", "tstamp", "renam", "renumber"],
        "preserv" => &["identity", "sync", "migrat"],
        "usb" => &["diffpair", "differential", "constraints"],
        "diffpair" | "differential" => &["diffpair", "usb", "polarity", "gap", "constraints"],
        "skew" => &["match", "length", "constraints", "dru"],
        "length" => &["skew", "trace", "constraints", "dru"],
        "match" => &["skew", "length", "constraints"],
        "sync" | "synchron" | "synchroniz" => &["sync", "netlist", "board", "workflow"],
        "netlist" => &["sync", "workflow", "kicad"],
        "rule" | "dru" | "drc" | "constraint" => &["constraints", "rules", "length", "skew", "diffpair"],
        "fmt" | "format" => &["fmt", "syntax"],
        "check" | "lint" | "equiv" | "verif" => &["workflow", "principles", "check"],
        "ir" => &["workflow", "syntax", "ir"],
        "leaf" | "gen-leaf" => &["gen-leaf", "syntax", "workflow"],
        "mcp" => &["mcp", "server", "agent"],
        "migrat" | "port" | "import" => &["migration", "identity", "sync"],
        "explain" | "guid" | "help" => &["principles", "workflow"],
        _ => &[],
    }
}

fn page_open_command(engine: &DocEngine, page: &DocPage) -> String {
    let subcmd = if page.category.eq_ignore_ascii_case("rule") {
        &engine.explain_subcommand
    } else {
        &engine.guide_subcommand
    };
    format!("{} {} {}", engine.binary_name, subcmd, page.id)
}

fn token_matches_set(query_tok: &str, query_stem: &str, field_tokens: &HashSet<String>, field_stems: &HashSet<String>) -> bool {
    field_tokens.contains(query_tok)
        || field_stems.contains(query_stem)
        || (query_stem.len() >= 5
            && field_stems.iter().any(|s| {
                s.len() >= 5
                    && query_stem.len().abs_diff(s.len()) <= 2
                    && (s.starts_with(query_stem) || query_stem.starts_with(s.as_str()))
            }))
}

fn score_page(page: &DocPage, raw_query: &str, query_tokens: &[String]) -> (usize, Vec<String>) {
    let q_lower = raw_query.trim().to_ascii_lowercase();
    if q_lower.is_empty() || query_tokens.is_empty() {
        return (0, Vec::new());
    }

    let id_lower = page.id.to_ascii_lowercase();
    let title_lower = page.title.to_ascii_lowercase();
    let summary_lower = page.summary.to_ascii_lowercase();
    let body_lower = page.source_content.to_ascii_lowercase();

    let id_alias_text = {
        let mut s = id_lower.clone();
        for a in &page.aliases {
            s.push(' ');
            s.push_str(&a.to_ascii_lowercase());
        }
        s
    };
    let headings_text = page
        .sections
        .iter()
        .map(|sec| sec.heading.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");

    let id_tokens: HashSet<String> = tokenize_text(&id_alias_text, false).into_iter().collect();
    let id_stems: HashSet<String> = id_tokens.iter().map(|t| normalize_stem(t)).collect();

    let title_tokens: HashSet<String> = tokenize_text(&title_lower, false).into_iter().collect();
    let title_stems: HashSet<String> = title_tokens.iter().map(|t| normalize_stem(t)).collect();

    let summary_tokens: HashSet<String> = tokenize_text(&summary_lower, false).into_iter().collect();
    let summary_stems: HashSet<String> = summary_tokens.iter().map(|t| normalize_stem(t)).collect();

    let heading_tokens: HashSet<String> = tokenize_text(&headings_text, false).into_iter().collect();
    let heading_stems: HashSet<String> = heading_tokens.iter().map(|t| normalize_stem(t)).collect();

    let body_tokens: HashSet<String> = tokenize_text(&body_lower, false).into_iter().collect();
    let body_stems: HashSet<String> = body_tokens.iter().map(|t| normalize_stem(t)).collect();

    let mut score = 0usize;
    let mut matched_terms: Vec<String> = Vec::new();
    let mut direct_hits = 0usize;
    let mut any_hits = 0usize;
    let mut metadata_hits = 0usize;

    // Exact ID or alias match
    if id_lower == q_lower || page.aliases.iter().any(|a| a.eq_ignore_ascii_case(&q_lower)) {
        score += 200;
        metadata_hits += 1;
    }

    // Phrase substring boosts (very strong for multi-word task phrases)
    if title_lower.contains(&q_lower) {
        score += 45;
        metadata_hits += 1;
    }
    if summary_lower.contains(&q_lower) {
        score += 30;
        metadata_hits += 1;
    }
    if body_lower.contains(&q_lower) {
        score += 18;
    }

    // Explicit command mention boost: e.g. query "graph" or "sync" matching `kinema graph` / `kinema sync`
    let cmd_needle = format!("kinema {}", q_lower);
    if body_lower.contains(&cmd_needle) {
        score += 24;
        metadata_hits += 1;
    }

    for tok in query_tokens {
        let stem = normalize_stem(tok);
        let mut tok_direct = 0usize;
        let mut tok_meta = false;

        if token_matches_set(tok, &stem, &id_tokens, &id_stems) {
            tok_direct += 22;
            tok_meta = true;
        }
        if token_matches_set(tok, &stem, &title_tokens, &title_stems) {
            tok_direct += 15;
            tok_meta = true;
        }
        if token_matches_set(tok, &stem, &summary_tokens, &summary_stems) {
            tok_direct += 11;
            tok_meta = true;
        }
        if token_matches_set(tok, &stem, &heading_tokens, &heading_stems) {
            tok_direct += 9;
            tok_meta = true;
        }
        if body_lower.contains(&format!("kinema {}", tok)) {
            tok_direct += 16;
            tok_meta = true;
        }
        if token_matches_set(tok, &stem, &body_tokens, &body_stems) {
            tok_direct += 4;
        }

        let mut tok_syn = 0usize;
        if tok_direct == 0 {
            for &syn in synonyms_for(&stem) {
                let syn_stem = normalize_stem(syn);
                if token_matches_set(syn, &syn_stem, &id_tokens, &id_stems) {
                    tok_syn = tok_syn.max(8);
                    tok_meta = true;
                } else if token_matches_set(syn, &syn_stem, &title_tokens, &title_stems) {
                    tok_syn = tok_syn.max(6);
                    tok_meta = true;
                } else if token_matches_set(syn, &syn_stem, &summary_tokens, &summary_stems) {
                    tok_syn = tok_syn.max(4);
                    tok_meta = true;
                } else if token_matches_set(syn, &syn_stem, &body_tokens, &body_stems) {
                    tok_syn = tok_syn.max(2);
                }
            }
        }

        if tok_direct > 0 {
            direct_hits += 1;
            any_hits += 1;
            if tok_meta {
                metadata_hits += 1;
            }
            score += tok_direct;
            matched_terms.push(tok.clone());
        } else if tok_syn > 0 {
            any_hits += 1;
            if tok_meta {
                metadata_hits += 1;
            }
            score += tok_syn;
            matched_terms.push(tok.clone());
        }
    }

    if any_hits == 0 {
        return (0, Vec::new());
    }

    // Avoid spurious body-only hits on multi-word unrelated queries
    if query_tokens.len() >= 3 && any_hits == 1 && metadata_hits == 0 {
        return (0, Vec::new());
    }

    // Coverage bonus: strongly prefer pages covering more of the user's task terms
    score += direct_hits * 12 + any_hits * 4;
    if direct_hits == query_tokens.len() && query_tokens.len() > 1 {
        score += 20;
    }

    // Mild preference for guides over individual error rules on general queries
    let is_guide = !page.category.eq_ignore_ascii_case("rule");
    if is_guide && score > 0 {
        score += 4;
    }

    (score, matched_terms)
}

fn is_index_or_toc_page(page: &DocPage) -> bool {
    let id = page.id.to_ascii_lowercase();
    let cat = page.category.to_ascii_lowercase();
    matches!(id.as_str(), "summary" | "readme" | "introduction" | "index") || cat == "intro"
}

/// Offline ranked search across all embedded documentation pages by task phrase, command name,
/// title, aliases, summary, section headings, and examples.
pub fn search_topics(engine: &DocEngine, query: &str, limit: usize) -> Vec<TopicSuggestion> {
    let mut query_tokens = tokenize_text(query, true);
    if query_tokens.is_empty() {
        // Fallback if query consisted solely of stop words or single short word
        query_tokens = tokenize_text(query, false);
    }
    if query_tokens.is_empty() {
        return Vec::new();
    }

    let mut ranked: Vec<TopicSuggestion> = Vec::new();
    for page in &engine.index.pages {
        if is_index_or_toc_page(page) {
            continue;
        }
        let (score, matched_terms) = score_page(page, query, &query_tokens);
        if score >= 6 {
            ranked.push(TopicSuggestion {
                id: page.id.clone(),
                title: page.title.clone(),
                category: page.category.clone(),
                summary: page.summary.clone(),
                command: page_open_command(engine, page),
                score,
                matched_terms,
            });
        }
    }

    // Drop very low tail scores when strong matches exist
    ranked.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
    if let Some(top) = ranked.first() {
        let cutoff = (top.score / 4).max(6);
        ranked.retain(|s| s.score >= cutoff);
    }
    ranked.truncate(limit);
    ranked
}

pub fn render_suggestions_text(
    query: &str,
    suggestions: &[TopicSuggestion],
    is_not_found: bool,
    mode: RenderMode,
) -> String {
    let mut out = String::new();
    if is_not_found {
        out.push_str(&format!(
            "Topic '{}' not found in documentation index.\n",
            query
        ));
    }

    if suggestions.is_empty() {
        if is_not_found {
            out.push_str("No matching topics found. Run 'kinema guide' to browse all available topics.\n");
        } else {
            out.push_str(&format!(
                "No documentation topics matched '{}'. Run 'kinema guide' to browse all available topics.\n",
                query
            ));
        }
        return out;
    }

    if is_not_found {
        out.push_str("\nSuggested topics:\n");
    } else {
        out.push_str(&format!("Matching topics for '{}':\n\n", query));
    }

    for s in suggestions {
        if mode == RenderMode::Terminal {
            out.push_str(&format!(
                "  * \x1b[1m{}\x1b[0m ({}): {} \x1b[90m(`{}`)\x1b[0m\n",
                s.id, s.title, s.summary, s.command
            ));
        } else {
            out.push_str(&format!(
                "  * **{}** ({}): {} (`{}`)\n",
                s.id, s.title, s.summary, s.command
            ));
        }
    }
    out
}

pub fn render_topic_index_json(engine: &DocEngine) -> serde_json::Value {
    let mut grouped: HashMap<String, Vec<serde_json::Value>> = HashMap::new();
    for page in &engine.index.pages {
        grouped.entry(page.category.clone()).or_default().push(serde_json::json!({
            "id": page.id,
            "title": page.title,
            "summary": page.summary,
            "aliases": page.aliases,
            "command": page_open_command(engine, page),
        }));
    }
    serde_json::json!({
        "tool": engine.binary_name,
        "topics": engine.index.pages.iter().map(|page| serde_json::json!({
            "id": page.id,
            "title": page.title,
            "category": page.category,
            "summary": page.summary,
            "aliases": page.aliases,
            "command": page_open_command(engine, page),
        })).collect::<Vec<_>>(),
        "categories": grouped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use kinema_lint::codes;

    #[test]
    fn test_all_diagnostic_codes_have_documentation_pages() {
        let engine = build_doc_engine();
        let missing = engine.missing_pages(codes::ALL);
        assert!(
            missing.is_empty(),
            "Diagnostic codes missing documentation pages in docs/rules/: {:?}",
            missing
        );
    }

    #[test]
    fn test_summary_md_consistent() {
        let engine = build_doc_engine();
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace_root = manifest_dir.parent().unwrap().parent().unwrap();
        let summary_path = workspace_root.join("docs/SUMMARY.md");

        let generated = engine.summary_md();
        agent_man::assert_or_bless(&summary_path, &generated)
            .expect("SUMMARY.md is not up to date. Run with AGENT_MAN_BLESS=1 cargo test to update.");
    }

    #[test]
    fn test_skill_md_consistent() {
        let engine = build_doc_engine();
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace_root = manifest_dir.parent().unwrap().parent().unwrap();
        let skill_path = workspace_root.join("skills/kinema/SKILL.md");

        let generated = engine.skill_md(
            "kinema-pcb-design",
            "Design, modify, route, and verify printed circuit boards (PCBs) in KiCad using kinema.",
        );
        agent_man::assert_or_bless(&skill_path, &generated)
            .expect("SKILL.md is not up to date. Run with AGENT_MAN_BLESS=1 cargo test to update.");
    }

    #[test]
    fn test_llms_txt_consistent() {
        let engine = build_doc_engine();
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace_root = manifest_dir.parent().unwrap().parent().unwrap();
        let llms_path = workspace_root.join("llms.txt");

        let generated = engine.llms_txt();
        agent_man::assert_or_bless(&llms_path, &generated)
            .expect("llms.txt is not up to date. Run with AGENT_MAN_BLESS=1 cargo test to update.");
    }

    #[test]
    fn test_doc_links_valid() {
        let engine = build_doc_engine();
        let broken = engine.broken_links();
        assert!(
            broken.is_empty(),
            "Found broken internal markdown links in documentation:\n{:#?}",
            broken
        );
    }

    #[test]
    fn test_verilog_code_blocks_valid() {
        let engine = build_doc_engine();
        let blocks = engine.code_blocks("verilog");
        assert!(
            !blocks.is_empty(),
            "Expected at least one verilog code block in documentation"
        );

        for block in &blocks {
            if let Err(e) = kinema_syntax::parser::parse(&block.path, &block.source) {
                panic!(
                    "Failed to parse verilog code block in {}:{}: {:?}\nSource:\n{}",
                    block.path, block.line, e, block.source
                );
            }
        }
    }

    #[test]
    fn test_schematic_svg_discoverability() {
        let engine = build_doc_engine();

        // #16: All three exact queries reach the schematic guide with kinema graph & netlistsvg
        for query in ["schematic", "svg", "graph"] {
            let page = engine
                .lookup_exact(query)
                .unwrap_or_else(|| panic!("Expected exact topic/alias match for '{}'", query));
            assert_eq!(page.id, "schematic", "Query '{}' should resolve to schematic guide", query);
            assert!(
                page.source_content.contains("kinema graph"),
                "schematic guide must show kinema graph"
            );
            assert!(
                page.source_content.contains("netlistsvg"),
                "schematic guide must distinguish external netlistsvg renderer"
            );
        }

        // Fresh agent natural-language prompt without knowing renderer name
        let hits = search_topics(&engine, "show me a schematic of this project", 5);
        assert!(
            !hits.is_empty() && hits[0].id == "schematic",
            "Expected 'schematic' as top result for natural-language prompt, got: {:?}",
            hits
        );
        assert!(
            !hits
                .iter()
                .any(|h| h.id.eq_ignore_ascii_case("summary") || h.id.eq_ignore_ascii_case("readme")),
            "TOC/index pages (SUMMARY/readme) must not appear in search results: {:?}",
            hits
        );
    }

    #[test]
    fn test_task_oriented_guide_search() {
        let engine = build_doc_engine();

        let cases: &[(&str, &str)] = &[
            ("generate schematic", "schematic"),
            ("place bypass capacitor", "connection"),
            ("preserve tracks when renaming", "identity"),
            ("maximum trace length", "constraints"),
            ("length matching", "constraints"),
            ("skew", "constraints"),
            ("diffpair", "constraints"),
            ("USB", "constraints"),
            ("placement decoupling", "connection"),
            ("headless sync", "workflow"),
        ];

        for &(phrase, expected_id) in cases {
            let hits = search_topics(&engine, phrase, 5);
            assert!(
                hits.iter().take(2).any(|h| h.id == expected_id),
                "Task query '{}' should rank '{}' near top, got: {:?}",
                phrase,
                expected_id,
                hits
            );
            assert!(
                !hits
                    .iter()
                    .any(|h| h.id.eq_ignore_ascii_case("summary") || h.id.eq_ignore_ascii_case("readme")),
                "Task query '{}' must not return TOC/index pages: {:?}",
                phrase,
                hits
            );
        }

        // Unrelated query must return empty suggestions (clear no-match)
        let none = search_topics(&engine, "zxqjv completely unrelated banana", 5);
        assert!(
            none.is_empty(),
            "Unrelated query must produce no suggestions, got: {:?}",
            none
        );
    }

    #[test]
    fn test_all_advertised_cli_commands_are_discoverable() {
        let engine = build_doc_engine();
        let cmd = crate::Cli::command();

        for sub in cmd.get_subcommands() {
            let name = sub.get_name();
            if name == "help" {
                continue;
            }
            let hits = search_topics(&engine, name, 5);
            assert!(
                !hits.is_empty(),
                "Advertised CLI subcommand '{}' has no discoverable documentation path!",
                name
            );
            let needle = format!("kinema {}", name);
            let has_doc_ref = hits.iter().any(|h| {
                engine
                    .lookup_exact(&h.id)
                    .is_some_and(|p| p.source_content.contains(&needle))
            });
            assert!(
                has_doc_ref,
                "Discoverable docs for subcommand '{}' ({:?}) do not document '{}'",
                name,
                hits.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(),
                needle
            );
        }
    }
}
