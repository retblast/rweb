use std::env;

pub const USAGE: &str = "\
rweb - native Wayland web browser powered by GPUI, Meniscus, and Ladybird

Usage:
  rweb [OPTIONS] [URL...]

Options:
  -h, --help         Show this help text
  -V, --version      Show version information
      --smoke-test   Initialize the Ladybird backend, load the start page, and exit
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliOutcome {
    Help,
    Version,
    SmokeTest { url: Option<String> },
    Launch { urls: Vec<String> },
}

pub fn parse_from_env() -> Result<CliOutcome, String> {
    parse(env::args().skip(1))
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<CliOutcome, String> {
    let mut urls = Vec::new();
    let mut smoke_test = false;
    let mut after_dashdash = false;

    for arg in args {
        if after_dashdash {
            urls.push(arg);
            continue;
        }
        match arg.as_str() {
            "--" => after_dashdash = true,
            "-h" | "--help" => return Ok(CliOutcome::Help),
            "-V" | "--version" => return Ok(CliOutcome::Version),
            "--smoke-test" => smoke_test = true,
            flag if flag.starts_with('-') => {
                return Err(format!("unknown option: {flag}"));
            }
            url => urls.push(url.to_owned()),
        }
    }

    if smoke_test {
        Ok(CliOutcome::SmokeTest {
            url: urls.into_iter().next(),
        })
    } else {
        Ok(CliOutcome::Launch { urls })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_parse_help_and_version() {
        assert_eq!(parse(["--help".into()]), Ok(CliOutcome::Help));
        assert_eq!(parse(["-h".into()]), Ok(CliOutcome::Help));
        assert_eq!(parse(["--version".into()]), Ok(CliOutcome::Version));
        assert_eq!(parse(["-V".into()]), Ok(CliOutcome::Version));
    }

    #[test]
    fn test_cli_parse_urls_and_smoke_test() {
        assert_eq!(
            parse(["https://ladybird.org".into(), "https://example.com".into()]),
            Ok(CliOutcome::Launch {
                urls: vec!["https://ladybird.org".into(), "https://example.com".into(),],
            })
        );
        assert_eq!(
            parse(["--smoke-test".into()]),
            Ok(CliOutcome::SmokeTest { url: None })
        );
        assert!(parse(["--nope".into()]).is_err());
    }
}
