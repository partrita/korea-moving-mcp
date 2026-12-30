//! A small XML reader for the XML responses of public data APIs
//! (data.go.kr 실거래가, OpenAPI_ServiceResponse 오류 문서 등).
//!
//! It is deliberately not a full XML processor: no namespaces, no DTD
//! validation. It handles what those responses contain — a declaration,
//! comments, elements with attributes, self-closing tags, CDATA sections and
//! the five predefined entities plus numeric character references — and it
//! keeps the whole tree in memory.

/// One XML element.
#[derive(Debug, Clone, PartialEq)]
pub struct XmlNode {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<XmlNode>,
    /// Concatenated text directly inside this element (entity-decoded).
    pub text: String,
}

impl XmlNode {
    /// First direct child with the given tag name.
    pub fn child(&self, name: &str) -> Option<&XmlNode> {
        self.children.iter().find(|c| c.name == name)
    }

    /// All direct children with the given tag name.
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a XmlNode> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// Trimmed text of the first direct child with this name (if any).
    pub fn child_text(&self, name: &str) -> Option<String> {
        self.child(name).map(|c| c.text.trim().to_string())
    }

    /// Text of the first direct child matching `path` (sequence of tag names).
    pub fn path_text(&self, path: &[&str]) -> Option<String> {
        let mut node = self;
        for step in path {
            node = node.child(step)?;
        }
        Some(node.text.trim().to_string())
    }

    /// Every descendant (including self) whose tag name matches.
    pub fn descendants<'a>(&'a self, name: &str, out: &mut Vec<&'a XmlNode>) {
        if self.name == name {
            out.push(self);
        }
        for child in &self.children {
            child.descendants(name, out);
        }
    }

    /// Collect all descendants named `name`.
    pub fn find_all<'a>(&'a self, name: &str) -> Vec<&'a XmlNode> {
        let mut out = Vec::new();
        self.descendants(name, &mut out);
        out
    }

    /// Attribute value by name.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Parse an XML document and return its root element.
pub fn parse(input: &str) -> Result<XmlNode, String> {
    let trimmed = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut parser = Parser {
        src: trimmed.as_bytes(),
        text: trimmed,
        pos: 0,
    };
    parser.skip_prolog()?;
    let root = parser.parse_element(0)?;
    Ok(root)
}

struct Parser<'a> {
    src: &'a [u8],
    text: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn starts_with(&self, pat: &str) -> bool {
        self.src[self.pos..].starts_with(pat.as_bytes())
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    /// Skip everything before the root element: XML declaration, DOCTYPE,
    /// comments and whitespace.
    fn skip_prolog(&mut self) -> Result<(), String> {
        loop {
            self.skip_ws();
            if self.starts_with("<?") {
                match self.text[self.pos..].find("?>") {
                    Some(end) => self.pos += end + 2,
                    None => return Err("XML 선언이 닫히지 않았습니다".to_string()),
                }
            } else if self.starts_with("<!--") {
                match self.text[self.pos..].find("-->") {
                    Some(end) => self.pos += end + 3,
                    None => return Err("XML 주석이 닫히지 않았습니다".to_string()),
                }
            } else if self.starts_with("<!") {
                // DOCTYPE or similar: skip to the matching '>' (respecting brackets).
                let mut depth = 0usize;
                while let Some(b) = self.peek() {
                    self.pos += 1;
                    match b {
                        b'[' => depth += 1,
                        b']' => depth = depth.saturating_sub(1),
                        b'>' if depth == 0 => break,
                        _ => {}
                    }
                }
            } else {
                return Ok(());
            }
        }
    }

    fn parse_name(&mut self) -> Result<String, String> {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':') || b >= 0x80 {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(format!("XML 태그 이름을 읽지 못했습니다 (위치 {start})"));
        }
        Ok(self.text[start..self.pos].to_string())
    }

    fn parse_element(&mut self, depth: usize) -> Result<XmlNode, String> {
        if depth > 64 {
            return Err("XML 중첩이 너무 깊습니다".to_string());
        }
        if !self.starts_with("<") {
            return Err(format!("XML 요소가 아닙니다 (위치 {})", self.pos));
        }
        self.pos += 1;
        let name = self.parse_name()?;
        let mut attrs = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'/') if self.starts_with("/>") => {
                    self.pos += 2;
                    return Ok(XmlNode {
                        name,
                        attrs,
                        children: Vec::new(),
                        text: String::new(),
                    });
                }
                Some(b'>') => {
                    self.pos += 1;
                    break;
                }
                Some(_) => {
                    let attr_name = self.parse_name()?;
                    self.skip_ws();
                    if !self.starts_with("=") {
                        // Attribute without value (not expected in these APIs): keep going.
                        attrs.push((attr_name, String::new()));
                        continue;
                    }
                    self.pos += 1;
                    self.skip_ws();
                    let quote = match self.peek() {
                        Some(q @ (b'"' | b'\'')) => {
                            self.pos += 1;
                            q
                        }
                        _ => return Err("XML 속성 값에 따옴표가 없습니다".to_string()),
                    };
                    let vstart = self.pos;
                    while let Some(b) = self.peek() {
                        if b == quote {
                            break;
                        }
                        self.pos += 1;
                    }
                    let raw = &self.text[vstart..self.pos];
                    self.pos += 1; // closing quote
                    attrs.push((attr_name, decode_entities(raw)));
                }
                None => return Err("XML 요소가 닫히지 않았습니다".to_string()),
            }
        }

        let mut node = XmlNode {
            name,
            attrs,
            children: Vec::new(),
            text: String::new(),
        };

        loop {
            if self.pos >= self.src.len() {
                return Err(format!("XML <{}> 요소가 닫히지 않았습니다", node.name));
            }
            if self.starts_with("</") {
                self.pos += 2;
                let close = self.parse_name()?;
                self.skip_ws();
                if self.peek() == Some(b'>') {
                    self.pos += 1;
                }
                if close != node.name {
                    return Err(format!(
                        "XML 닫는 태그가 맞지 않습니다: <{}> … </{}>",
                        node.name, close
                    ));
                }
                break;
            } else if self.starts_with("<!--") {
                match self.text[self.pos..].find("-->") {
                    Some(end) => self.pos += end + 3,
                    None => return Err("XML 주석이 닫히지 않았습니다".to_string()),
                }
            } else if self.starts_with("<![CDATA[") {
                let start = self.pos + "<![CDATA[".len();
                match self.text[start..].find("]]>") {
                    Some(end) => {
                        node.text.push_str(&self.text[start..start + end]);
                        self.pos = start + end + 3;
                    }
                    None => return Err("CDATA 구역이 닫히지 않았습니다".to_string()),
                }
            } else if self.starts_with("<?") {
                match self.text[self.pos..].find("?>") {
                    Some(end) => self.pos += end + 2,
                    None => return Err("XML 처리 명령이 닫히지 않았습니다".to_string()),
                }
            } else if self.starts_with("<") {
                let child = self.parse_element(depth + 1)?;
                node.children.push(child);
            } else {
                let start = self.pos;
                while let Some(b) = self.peek() {
                    if b == b'<' {
                        break;
                    }
                    self.pos += 1;
                }
                let raw = &self.text[start..self.pos];
                node.text.push_str(&decode_entities(raw));
            }
        }
        Ok(node)
    }
}

/// Decode the predefined XML entities and numeric character references.
pub fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi) = input[i..].find(';') {
                let entity = &input[i + 1..i + semi];
                let decoded: Option<char> = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                        u32::from_str_radix(&entity[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                    }
                    _ if entity.starts_with('#') => {
                        entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                    }
                    _ => None,
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    i += semi + 1;
                    continue;
                }
            }
        }
        // Fall back: copy the current character as-is.
        let ch = input[i..].chars().next().unwrap_or('\u{fffd}');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_transaction_shape() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<response>
  <header><resultCode>000</resultCode><resultMsg>OK</resultMsg></header>
  <body>
    <items>
      <item>
        <aptNm>인왕산아이파크</aptNm>
        <dealAmount>115,000</dealAmount>
        <excluUseAr>84.858</excluUseAr>
        <dealYear>2025</dealYear>
        <dealMonth>1</dealMonth>
        <dealDay>18</dealDay>
      </item>
      <item>
        <aptNm>등촌 &amp; 래미안</aptNm>
        <dealAmount>90,000</dealAmount>
      </item>
    </items>
    <numOfRows>10</numOfRows>
    <pageNo>1</pageNo>
    <totalCount>2</totalCount>
  </body>
</response>"#;
        let root = parse(xml).unwrap();
        assert_eq!(root.name, "response");
        assert_eq!(
            root.path_text(&["header", "resultCode"]).as_deref(),
            Some("000")
        );
        assert_eq!(
            root.path_text(&["body", "totalCount"]).as_deref(),
            Some("2")
        );
        let items = root.find_all("item");
        assert_eq!(items.len(), 2);
        assert_eq!(
            items[0].child_text("aptNm").as_deref(),
            Some("인왕산아이파크")
        );
        assert_eq!(
            items[0].child_text("dealAmount").as_deref(),
            Some("115,000")
        );
        assert_eq!(
            items[1].child_text("aptNm").as_deref(),
            Some("등촌 & 래미안")
        );
    }

    #[test]
    fn handles_self_closing_and_empty_items() {
        let xml = "<response><header><resultCode>000</resultCode></header><body><items /><totalCount>0</totalCount></body></response>";
        let root = parse(xml).unwrap();
        assert!(root.find_all("item").is_empty());
        assert_eq!(
            root.path_text(&["body", "totalCount"]).as_deref(),
            Some("0")
        );
    }

    #[test]
    fn handles_gateway_error_document_with_attributes() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<OpenAPI_ServiceResponse>
  <cmmMsgHeader>
    <errMsg>SERVICE ERROR</errMsg>
    <returnAuthMsg>SERVICE_KEY_IS_NOT_REGISTERED_ERROR</returnAuthMsg>
    <returnReasonCode>30</returnReasonCode>
  </cmmMsgHeader>
</OpenAPI_ServiceResponse>"#;
        let root = parse(xml).unwrap();
        assert_eq!(root.name, "OpenAPI_ServiceResponse");
        assert_eq!(root.find_all("returnReasonCode")[0].text.trim(), "30");
        assert_eq!(
            root.find_all("returnAuthMsg")[0].text.trim(),
            "SERVICE_KEY_IS_NOT_REGISTERED_ERROR"
        );
    }

    #[test]
    fn handles_cdata_comments_and_entities() {
        let xml = "<a><!-- note --><b><![CDATA[x < y & z]]></b><c>&lt;tag&gt; &#44032; &#xAC00;</c><d attr='v&amp;w' /></a>";
        let root = parse(xml).unwrap();
        assert_eq!(root.child_text("b").as_deref(), Some("x < y & z"));
        assert_eq!(root.child_text("c").as_deref(), Some("<tag> 가 가"));
        assert_eq!(root.child("d").unwrap().attr("attr"), Some("v&w"));
    }

    #[test]
    fn reports_mismatched_tags() {
        let err = parse("<a><b></a>").unwrap_err();
        assert!(err.contains("맞지 않습니다"), "unexpected: {err}");
    }
}
