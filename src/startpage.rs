pub const NEWTAB_URL: &str = "rweb://newtab";

pub fn resolve_input(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(NEWTAB_URL) {
        return NEWTAB_URL.to_owned();
    }
    if trimmed.contains("://")
        || trimmed.starts_with("about:")
        || trimmed.starts_with("data:")
        || trimmed.starts_with("file:")
    {
        return trimmed.to_owned();
    }
    if looks_like_host(trimmed) {
        if trimmed.starts_with("localhost") || trimmed.starts_with("127.0.0.1") {
            return format!("http://{trimmed}");
        }
        return format!("https://{trimmed}");
    }
    let encoded = percent_encode_query(trimmed);
    format!("https://duckduckgo.com/?q={encoded}")
}

fn looks_like_host(input: &str) -> bool {
    if input.contains(' ') {
        return false;
    }
    if input == "localhost"
        || input.starts_with("localhost:")
        || input.starts_with("localhost/")
        || input.starts_with("127.0.0.1")
    {
        return true;
    }
    let host = input.split('/').next().unwrap_or(input);
    let host = host.split(':').next().unwrap_or(host);
    host.contains('.')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            b => {
                out.push('%');
                out.push(hex_upper(b >> 4));
                out.push(hex_upper(b & 0x0f));
            }
        }
    }
    out
}

fn hex_upper(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + (nibble - 10)) as char,
        _ => '0',
    }
}

pub fn newtab_html(accent_hex: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>New Tab — rweb</title>
<style>
  :root {{
    --accent: {accent_hex};
    --bg: #0f161c;
    --card: rgba(255, 255, 255, 0.06);
    --card-hover: rgba(255, 255, 255, 0.11);
    --border: rgba(255, 255, 255, 0.10);
    --ink: #ecf2f7;
    --muted: #93a4b3;
  }}
  * {{ box-sizing: border-box; }}
  html, body {{
    margin: 0;
    min-height: 100vh;
    background: radial-gradient(circle at 20% 15%, rgba(53, 132, 228, 0.18), transparent 45%),
                radial-gradient(circle at 80% 80%, rgba(16, 185, 129, 0.10), transparent 45%),
                var(--bg);
    color: var(--ink);
    font-family: system-ui, -apple-system, sans-serif;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 32px;
  }}
  .container {{
    width: 100%;
    max-width: 720px;
    text-align: center;
  }}
  .badge {{
    display: inline-block;
    font-size: 12px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--accent);
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 999px;
    padding: 5px 14px;
    margin-bottom: 18px;
    background: rgba(255, 255, 255, 0.04);
  }}
  h1 {{
    margin: 0 0 8px 0;
    font-size: 46px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }}
  .subtitle {{
    margin: 0 0 36px 0;
    color: var(--muted);
    font-size: 15px;
  }}
  .grid {{
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 12px;
  }}
  a.tile {{
    display: block;
    text-decoration: none;
    color: var(--ink);
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 16px;
    padding: 18px 16px;
    transition: background 0.15s ease, transform 0.15s ease;
  }}
  a.tile:hover {{
    background: var(--card-hover);
    transform: translateY(-2px);
  }}
  .tile-title {{
    font-size: 15px;
    font-weight: 600;
    margin-bottom: 4px;
  }}
  .tile-url {{
    font-size: 12px;
    color: var(--muted);
  }}
  .footer {{
    margin-top: 32px;
    font-size: 12px;
    color: var(--muted);
  }}
  kbd {{
    background: rgba(255, 255, 255, 0.08);
    border: 1px solid rgba(255, 255, 255, 0.14);
    border-radius: 6px;
    padding: 2px 6px;
    font-family: ui-monospace, monospace;
    font-size: 11px;
  }}
</style>
</head>
<body>
  <main class="container">
    <div class="badge">Ladybird &middot; GPUI &middot; Meniscus</div>
    <h1>rweb</h1>
    <p class="subtitle">Native Wayland browsing with LibWeb rendering and sea-glass chrome.</p>
    <div class="grid">
      <a class="tile" href="https://ladybird.org">
        <div class="tile-title">Ladybird</div>
        <div class="tile-url">ladybird.org</div>
      </a>
      <a class="tile" href="https://github.com/retblast/meniscus">
        <div class="tile-title">Meniscus</div>
        <div class="tile-url">github.com/retblast</div>
      </a>
      <a class="tile" href="https://example.com">
        <div class="tile-title">Example</div>
        <div class="tile-url">example.com</div>
      </a>
      <a class="tile" href="https://en.wikipedia.org">
        <div class="tile-title">Wikipedia</div>
        <div class="tile-url">en.wikipedia.org</div>
      </a>
    </div>
    <p class="footer">
      <kbd>Ctrl+L</kbd> Address &nbsp;&middot;&nbsp;
      <kbd>Ctrl+T</kbd> New tab &nbsp;&middot;&nbsp;
      <kbd>Ctrl+W</kbd> Close tab &nbsp;&middot;&nbsp;
      <kbd>Ctrl+F</kbd> Find &nbsp;&middot;&nbsp;
      <kbd>Ctrl+H</kbd> Library
    </p>
  </main>
</body>
</html>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_input_urls_and_queries() {
        assert_eq!(resolve_input(""), NEWTAB_URL);
        assert_eq!(resolve_input("rweb://newtab"), NEWTAB_URL);
        assert_eq!(
            resolve_input("https://ladybird.org"),
            "https://ladybird.org"
        );
        assert_eq!(resolve_input("ladybird.org"), "https://ladybird.org");
        assert_eq!(resolve_input("localhost:8080"), "http://localhost:8080");
        assert_eq!(
            resolve_input("rust gpui browser"),
            "https://duckduckgo.com/?q=rust+gpui+browser"
        );
    }
}
