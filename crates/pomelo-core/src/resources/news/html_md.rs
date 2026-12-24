//! 轻量安全 HTML -> Markdown 清洗与摘要工具（剥离 script/style 与非 https 链接）。

pub fn html_to_markdown(html: &str, base_url: Option<&str>) -> String {
    let mut out = String::with_capacity(html.len().min(8192));
    let bytes = html.as_bytes();
    let mut i = 0;
    let mut skip_tag: Option<&'static str> = None;
    let mut in_pre = false;
    let mut link_href: Option<String> = None;
    let mut link_buf = String::new();

    while i < bytes.len() {
        if bytes[i] == b'<' {
            let Some(rel_end) = html[i..].find('>') else {
                break;
            };
            let raw_tag = &html[i + 1..i + rel_end];
            i += rel_end + 1;

            let trimmed = raw_tag.trim();
            if trimmed.starts_with("!--") {
                continue;
            }
            let is_close = trimmed.starts_with('/');
            let tag_body = trimmed.trim_start_matches('/').trim_end_matches('/').trim();
            let tag_name = tag_body
                .split(|c: char| c.is_ascii_whitespace() || c == '/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();

            if let Some(skip) = skip_tag {
                if is_close && tag_name == skip {
                    skip_tag = None;
                }
                continue;
            }
            if !is_close && (tag_name == "script" || tag_name == "style") {
                skip_tag = Some(if tag_name == "script" { "script" } else { "style" });
                continue;
            }

            let target = if link_href.is_some() { &mut link_buf } else { &mut out };
            match (tag_name.as_str(), is_close) {
                ("h1", false) => push_block(target, "# "),
                ("h2", false) => push_block(target, "## "),
                ("h3", false) => push_block(target, "### "),
                ("h4" | "h5" | "h6", false) => push_block(target, "#### "),
                ("h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div" | "section", true) => {
                    ensure_newlines(target, 2);
                }
                ("p", false) => ensure_newlines(target, 2),
                ("br", _) => target.push('\n'),
                ("hr", _) => {
                    ensure_newlines(target, 2);
                    target.push_str("---\n\n");
                }
                ("li", false) => {
                    ensure_newlines(target, 1);
                    target.push_str("- ");
                }
                ("li", true) => ensure_newlines(target, 1),
                ("ul" | "ol", true) => ensure_newlines(target, 2),
                ("blockquote", false) => {
                    ensure_newlines(target, 2);
                    target.push_str("> ");
                }
                ("blockquote", true) => ensure_newlines(target, 2),
                ("strong" | "b", _) => target.push_str("**"),
                ("em" | "i", _) => target.push('*'),
                ("pre", false) => {
                    in_pre = true;
                    ensure_newlines(target, 2);
                    target.push_str("```\n");
                }
                ("pre", true) => {
                    in_pre = false;
                    ensure_newlines(target, 1);
                    target.push_str("```\n\n");
                }
                ("code", _) if !in_pre => target.push('`'),
                ("a", false) => {
                    if let Some(href) = extract_attr(tag_body, "href")
                        .and_then(|u| resolve_safe_url(&u, base_url))
                    {
                        link_href = Some(href);
                        link_buf.clear();
                    }
                }
                ("a", true) => {
                    if let Some(href) = link_href.take() {
                        let label = collapse_whitespace(&link_buf);
                        link_buf.clear();
                        if !label.is_empty() {
                            out.push('[');
                            out.push_str(&label);
                            out.push_str("](");
                            out.push_str(&href);
                            out.push(')');
                        }
                    }
                }
                ("img", false) => {
                    if let Some(src) = extract_attr(tag_body, "src")
                        .and_then(|u| resolve_safe_url(&u, base_url))
                    {
                        let alt = extract_attr(tag_body, "alt")
                            .map(|a| collapse_whitespace(&decode_entities(&a)))
                            .unwrap_or_default();
                        ensure_newlines(target, 2);
                        target.push_str("![");
                        target.push_str(&alt);
                        target.push_str("](");
                        target.push_str(&src);
                        target.push_str(")\n\n");
                    }
                }
                _ => {}
            }
        } else {
            let next_lt = html[i..].find('<').map(|p| i + p).unwrap_or(bytes.len());
            if skip_tag.is_none() {
                let decoded = decode_entities(&html[i..next_lt]);
                let target = if link_href.is_some() { &mut link_buf } else { &mut out };
                if in_pre {
                    target.push_str(&decoded);
                } else {
                    let mut prev_space = target.ends_with([' ', '\n', '\t']);
                    for ch in decoded.chars() {
                        if ch.is_whitespace() {
                            if !prev_space {
                                target.push(' ');
                                prev_space = true;
                            }
                        } else {
                            target.push(ch);
                            prev_space = false;
                        }
                    }
                }
            }
            i = next_lt;
        }
    }

    if let Some(href) = link_href.take() {
        let label = collapse_whitespace(&link_buf);
        if !label.is_empty() {
            out.push_str(&format!("[{label}]({href})"));
        }
    }

    normalize_markdown_spacing(&out)
}

fn push_block(buf: &mut String, prefix: &str) {
    ensure_newlines(buf, 2);
    buf.push_str(prefix);
}

fn ensure_newlines(buf: &mut String, count: usize) {
    if buf.trim().is_empty() {
        return;
    }
    while buf.ends_with(' ') {
        buf.pop();
    }
    let trailing = buf.chars().rev().take_while(|&c| c == '\n').count();
    for _ in trailing..count {
        buf.push('\n');
    }
}

fn normalize_markdown_spacing(raw: &str) -> String {
    let mut lines = Vec::new();
    let mut blank_run = 0usize;
    for line in raw.replace("\r\n", "\n").lines() {
        let trimmed = line.trim_end();
        if trimmed.trim().is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !lines.is_empty() {
                lines.push(String::new());
            }
        } else {
            blank_run = 0;
            lines.push(trimmed.to_string());
        }
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn resolve_safe_url(raw: &str, base: Option<&str>) -> Option<String> {
    let u = decode_entities(raw.trim());
    if u.starts_with("https://") {
        Some(u)
    } else if u.starts_with('/') {
        base.map(|b| format!("{}{u}", b.trim_end_matches('/')))
    } else {
        None
    }
}

pub(crate) fn extract_attr(tag_body: &str, attr: &str) -> Option<String> {
    let lower = tag_body.to_ascii_lowercase();
    let needle = format!("{attr}=");
    let mut pos = 0;
    while let Some(idx) = lower[pos..].find(&needle) {
        let start = pos + idx;
        let boundary_ok = start == 0 || tag_body.as_bytes()[start - 1].is_ascii_whitespace();
        let val_start = start + needle.len();
        if boundary_ok && val_start < tag_body.len() {
            let rest = &tag_body[val_start..];
            if let Some(q) = rest.chars().next().filter(|&c| c == '"' || c == '\'') {
                let inner = &rest[1..];
                let end = inner.find(q)?;
                return Some(inner[..end].to_string());
            } else {
                let end = rest
                    .find(|c: char| c.is_ascii_whitespace() || c == '>')
                    .unwrap_or(rest.len());
                return Some(rest[..end].to_string());
            }
        }
        pos = val_start;
    }
    None
}

pub(crate) fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        if let Some(semi) = rest.find(';').filter(|&p| p <= 10) {
            let ent = &rest[1..semi];
            let replaced = match ent {
                "amp" => Some("&".to_string()),
                "lt" => Some("<".to_string()),
                "gt" => Some(">".to_string()),
                "quot" => Some("\"".to_string()),
                "apos" | "#39" => Some("'".to_string()),
                "nbsp" => Some(" ".to_string()),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                        .map(|c| c.to_string())
                }
                _ if ent.starts_with('#') => ent[1..]
                    .parse::<u32>()
                    .ok()
                    .and_then(char::from_u32)
                    .map(|c| c.to_string()),
                _ => None,
            };
            if let Some(val) = replaced {
                out.push_str(&val);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

pub(crate) fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn plain_summary_from_markdown(md: &str) -> String {
    let mut parts = Vec::new();
    for line in md.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("![")
            || trimmed.starts_with("```")
            || trimmed == "---"
        {
            continue;
        }
        let clean = trimmed
            .trim_start_matches('#')
            .trim_start_matches('>')
            .trim_start_matches('-')
            .trim_start_matches('*')
            .replace("**", "")
            .replace('`', "");
        let clean = collapse_whitespace(&clean);
        if !clean.is_empty() {
            parts.push(clean);
            if parts.iter().map(String::len).sum::<usize>() > 220 {
                break;
            }
        }
    }
    parts.join(" ")
}

pub(crate) fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}
