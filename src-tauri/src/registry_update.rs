//! In-app runtime registry updates: fetch each layer's upstream
//! `crates/larp-game/src/settings.rs`, parse it, diff it against the
//! vendored snapshot, and let the user review-then-apply the result.
//!
//! The vendored copies under [`crate::vendor`] are the offline baseline —
//! they ship with the app and always work. This module is the refresh
//! path: "Check for updates" fetches the upstream file, parses it with a
//! strict parser (anything off-shape fails the check and the app keeps
//! using the vendored registry), and shows the diff. "Apply" persists the
//! parsed upstream registry in [`crate::data_home`] with its provenance (source
//! URL + fetch time); from then on [`crate::settings_ini`] dispatches to
//! the override instead of the vendored snapshot. Nothing fetched ever
//! changes what the app writes without the explicit Apply click.
//!
//! The fetch config, copy scrub and fetch limits mirror
//! `tools/vendor-sources.mjs` exactly, so the in-app check and the
//! dev-time sync tooling never disagree about what upstream is.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, RwLock},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::runner::LayerId;

// ── Source config (mirrors tools/vendor-sources.mjs SOURCES) ─────────────

/// Where one runner's upstream `settings.rs` lives. Mirrors the SOURCES
/// map in `tools/vendor-sources.mjs` exactly: the repo slugs are
/// best-effort identification, not pinned provenance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SourceConfig {
    pub repo: &'static str,
    pub path: &'static str,
    pub r#ref: &'static str,
    /// Gitea/Forgejo host for non-GitHub repos; `None` = GitHub raw.
    pub host: Option<&'static str>,
}

/// The one path every runner's registry lives at upstream. Public so the
/// feed publisher (`examples/feed_publish.rs`) can spell the same source the
/// app's fallback fetch reaches.
pub const SETTINGS_PATH: &str = "crates/larp-game/src/settings.rs";

/// The source config for one runner — the same map the dev-time sync
/// tooling reads. LARPCity's GitHub repo is DMCA-blocked (since
/// 2026-12-16); the project mirrors it on a Gitea host at
/// git.larpcity.xyz, whose raw URLs use the `/raw/branch/<ref>/` form.
///
/// Sourced from the layer's [`crate::runner::LayerDescriptor`] — the single
/// place a layer's registry provenance is spelled.
fn source_for(runner: LayerId) -> SourceConfig {
    let d = runner.descriptor();
    SourceConfig {
        repo: d.registry_repo,
        path: SETTINGS_PATH,
        r#ref: d.registry_ref,
        host: d.registry_host,
    }
}

/// Whether a feed file's provenance fields spell the same source this build
/// would fetch for `runner` (see [`source_for`]). The feed consumer checks
/// this before trusting a feed file: if the layer's source map moved since the
/// feed was published, the feed's data is from a different source than this
/// build's fallback would reach, and the caller falls back to a direct fetch.
pub fn source_matches(
    repo: &str,
    path: &str,
    r#ref: &str,
    host: Option<&str>,
    runner: LayerId,
) -> bool {
    let cfg = source_for(runner);
    repo == cfg.repo && path == cfg.path && r#ref == cfg.r#ref && host == cfg.host
}

/// The raw-file URL for a source, in the same shape as
/// `rawUrl` in `tools/vendor-sources.mjs`. Public so the feed consumer
/// ([`crate::registry_feed`]) can spell the upstream URL from a feed file's
/// own provenance fields — one formatter, no drift between the two.
pub fn upstream_url(repo: &str, path: &str, r#ref: &str, host: Option<&str>) -> String {
    match host {
        None => format!(
            "https://raw.githubusercontent.com/{}/{}/{}",
            repo, r#ref, path
        ),
        Some(host) => format!("https://{}/{}/raw/branch/{}/{}", host, repo, r#ref, path),
    }
}

fn raw_url(cfg: &SourceConfig) -> String {
    upstream_url(cfg.repo, cfg.path, cfg.r#ref, cfg.host)
}

// ── Fetch ─────────────────────────────────────────────────────────────────

/// Total budget for one fetch — same as the dev-time tooling's
/// `FETCH_TIMEOUT_MS`.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// The User-Agent both the dev-time tooling and this fetch send. Public so
/// the feed consumer ([`crate::registry_feed`]) sends the same one.
pub const USER_AGENT: &str = "vicebench-check-vendor-sync";

/// A blocking agent with one shared timeout budget per request, matching
/// [`crate::plugin_install`]'s agent pattern. ureq's `read_to_string`
/// default cap is exactly 10 MiB — the dev-time tooling's
/// `MAX_RESPONSE_BYTES` — so the default read is the byte-capped read.
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .build()
        .new_agent()
}

/// A host that has moved often sends people to its home page, which would
/// otherwise read as a settings list with nothing in it.
fn looks_like_a_web_page(text: &str) -> bool {
    text.trim_start().starts_with('<')
}

/// Fetches one runner's upstream `settings.rs`, returning the URL it came
/// from and the raw text. Status hints mirror `fetchUpstream` in
/// `tools/vendor-sources.mjs` (404: slug/path/ref; 403/451: host refusing).
pub fn fetch_upstream(runner: LayerId) -> Result<(String, String)> {
    let url = raw_url(&source_for(runner));
    let mut response = match agent().get(&url).header("User-Agent", USER_AGENT).call() {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(404)) => bail!(
            "fetch failed for {url}: HTTP 404 — check the repo slug, path and ref; \
             the repo may be private, blocked, or the file may not exist at that ref"
        ),
        Err(ureq::Error::StatusCode(403)) | Err(ureq::Error::StatusCode(451)) => bail!(
            "fetch failed for {url}: HTTP {} — the host is refusing access \
             (rate limit, or the repo is blocked)",
            url
        ),
        Err(other) => bail!("fetch failed for {url}: {other}"),
    };
    let text = response
        .body_mut()
        .read_to_string()
        .with_context(|| format!("reading the response from {url}"))?;
    if looks_like_a_web_page(&text) {
        bail!(
            "{url} answers with a web page instead of the settings list: {} has probably moved its code",
            runner.display_name()
        );
    }
    Ok((url, text))
}

// ── Parsed registry (the override record shape) ──────────────────────────

/// One parsed setting, as the override store and the diff engine see it.
/// Owned strings throughout: this is persisted JSON and compared against
/// the vendored registry parsed the same way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingRecord {
    pub key: String,
    pub label: String,
    pub about: String,
    /// "picture" or "untested".
    pub page: String,
    /// Shape-based target classification: the Target variant name
    /// ("Field", "OutputSize", "UpscalerScale", …), whatever literal form
    /// the file uses.
    pub target: String,
    /// Whether the layer passes this at launch instead of writing it to
    /// the file (VODKA's Resolution). Only VODKA consults this.
    pub at_launch: bool,
    /// Whether the target is the profile-dependent upscaler scale, whose
    /// "auto" value counts as Default (VODKA's rule). Only VODKA uses it.
    pub upscaler_scale: bool,
    pub choices: Vec<ChoiceRecord>,
    pub when: WhenRecord,
    pub env: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChoiceRecord {
    pub text: String,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WhenRecord {
    Now,
    Reset,
    Start(String),
}

/// One runner's full parsed upstream registry: the SETTINGS array plus
/// LARPCity's renamed-key pairs (empty for the other two). When present in
/// the override store it fully replaces the vendored registry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunnerOverride {
    /// Where the registry was fetched from.
    pub source_url: String,
    /// When it was fetched, RFC3339 local time.
    pub fetched_at: String,
    pub settings: Vec<SettingRecord>,
    /// LARPCity's (old, current) key pairs; empty for VODKA and lmb.
    pub renamed_keys: Vec<(String, String)>,
}

// ── The strict parser ────────────────────────────────────────────────────

/// Parses one upstream (or vendored) `settings.rs` text into a
/// [`RunnerOverride`]-shaped registry. Strict: anything off-shape — an
/// unknown field, an unrecognized helper, a malformed literal — is an
/// error, and the caller fails safe to the vendored registry. Only the
/// `SETTINGS` array, the choice constants (including the `numbers!` macro
/// form), the `size`/`c`/`field`/`untested`/`picture`/`fov` helpers and
/// LARPCity's `RENAMED_KEYS` are read; everything else (headers, enums,
/// test modules, const-assert blocks) is skipped.
///
/// What each controller button does is left out. It's how one person likes to
/// play, it changes no frame, and a file's lines for it are kept as they are,
/// like any other this editor doesn't manage.
pub fn parse_settings(text: &str) -> Result<ParsedRegistry> {
    let toks = tokenize(text)?;
    let mut p = Parser {
        toks: &toks,
        pos: 0,
    };
    p.parse_file()
}

const CONTROLLER_PAGE: &str = "controller";

/// The parsed result: settings + renamed keys, ready to become a
/// [`RunnerOverride`] once provenance is attached.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedRegistry {
    pub settings: Vec<SettingRecord>,
    pub renamed_keys: Vec<(String, String)>,
}

// ── Tokenizer ────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum Tok<'a> {
    Ident(&'a str),
    Num(f64),
    Str(String),
    Punct(&'a str),
    /// A char literal (`'\u{2014}'` in VODKA's test module).
    Char(char),
}

/// Tokenizes the whole file: string-aware (handles `"` literals with `\`
/// escapes), skips `//`/`///` comments anywhere (including inside
/// `Setting { … }` literals), reads hex/decimal numbers, identifiers,
/// punctuation, and `'` as either a lifetime (`'static`) or a char
/// literal (backslash-escape form). No block comments exist in these
/// files.
fn tokenize(src: &str) -> Result<Vec<Tok<'_>>> {
    let mut toks: Vec<Tok<'_>> = Vec::new();
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match c {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'/' if i + 1 < b.len() && b[i + 1] == b'/' => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'"' => {
                let (s, next) = read_string(src, i)?;
                toks.push(Tok::Str(s));
                i = next;
            }
            b'\'' => {
                let (t, next) = read_quote(src, i)?;
                toks.push(t);
                i = next;
            }
            b'0'..=b'9' => {
                let (n, next) = read_number(src, i)?;
                toks.push(Tok::Num(n));
                i = next;
            }
            // A `-` directly followed by a digit is a negative literal
            // (`c("-1", -1.0)`). Binary minus is always spaced by rustfmt
            // (`x - 1`), and `->` is followed by `>`, so neither is read
            // as a number here.
            b'-' if i + 1 < b.len() && b[i + 1].is_ascii_digit() => {
                let (n, next) = read_number(src, i)?;
                toks.push(Tok::Num(n));
                i = next;
            }
            _ if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                toks.push(Tok::Ident(&src[start..i]));
            }
            _ => {
                // One whole character; `::` is one token the parser eats
                // as a unit. Non-ASCII outside strings/comments would be
                // off-shape anyway, but slicing a whole char keeps this
                // panic-free.
                let ch = src[i..]
                    .chars()
                    .next()
                    .expect("byte index is a char boundary");
                if c == b':' && i + 1 < b.len() && b[i + 1] == b':' {
                    toks.push(Tok::Punct("::"));
                    i += 2;
                } else {
                    toks.push(Tok::Punct(&src[i..i + ch.len_utf8()]));
                    i += ch.len_utf8();
                }
            }
        }
    }
    Ok(toks)
}

/// Reads a `"` string literal starting at `start`, unescaping `\\`, `\"`,
/// `\n`, `\t`, `\r`. (Escaped quotes do NOT exist in these files, but the
/// unescape is harmless; any other escape is off-shape.)
fn read_string(src: &str, start: usize) -> Result<(String, usize)> {
    let b = src.as_bytes();
    let mut i = start + 1;
    let mut out = String::new();
    loop {
        if i >= b.len() {
            bail!("unterminated string literal starting at byte {start}");
        }
        match b[i] {
            b'"' => return Ok((out, i + 1)),
            b'\\' => {
                if i + 1 >= b.len() {
                    bail!("unterminated escape in the string literal at byte {start}");
                }
                match b[i + 1] {
                    b'\\' => out.push('\\'),
                    b'"' => out.push('"'),
                    b'n' => out.push('\n'),
                    b't' => out.push('\t'),
                    b'r' => out.push('\r'),
                    other => bail!(
                        "unsupported escape \\{} in the string literal at byte {start}",
                        other as char
                    ),
                }
                i += 2;
            }
            _ => {
                let ch = src[i..]
                    .chars()
                    .next()
                    .expect("byte index is a char boundary");
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
}

/// Reads a `'`-quoted thing: a char literal (`'\u{2014}'`, backslash-escape
/// form) or a lifetime (`'static`). Char literals only exist inside test
/// modules in these files; lifetimes appear in signatures the parser
/// skips. Both are recognized so tokenizing the whole file is safe.
fn read_quote(src: &str, start: usize) -> Result<(Tok<'_>, usize)> {
    let b = src.as_bytes();
    if start + 1 < b.len() && b[start + 1] == b'\\' {
        // Char literal: read the escape, then expect `'`.
        if start + 2 >= b.len() {
            bail!("unterminated char literal at byte {start}");
        }
        let ch = match b[start + 2] {
            b'\\' => '\\',
            b'\'' => '\'',
            b'n' => '\n',
            b't' => '\t',
            b'r' => '\r',
            b'u' => {
                // `\u{...}` — only the value matters, and it's inert here.
                let rest = &src[start + 3..];
                let brace = rest.find('{').ok_or_else(|| {
                    anyhow::anyhow!("malformed \\u escape in the char literal at byte {start}")
                })?;
                let close = rest.find('}').ok_or_else(|| {
                    anyhow::anyhow!("unterminated \\u escape in the char literal at byte {start}")
                })?;
                let hex = &rest[brace + 1..close];
                let v = u32::from_str_radix(hex, 16)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| {
                        anyhow::anyhow!("invalid \\u escape in the char literal at byte {start}")
                    })?;
                // Consume through the closing brace + `'`.
                let after = start + 3 + close + 1;
                if after < b.len() && b[after] == b'\'' {
                    return Ok((Tok::Char(v), after + 1));
                }
                bail!("unterminated char literal at byte {start}");
            }
            other => bail!(
                "unsupported escape \\{} in the char literal at byte {start}",
                other as char
            ),
        };
        let next = start + 3;
        if next < b.len() && b[next] == b'\'' {
            return Ok((Tok::Char(ch), next + 1));
        }
        bail!("unterminated char literal at byte {start}");
    }
    // One whole char after the `'`.
    let ch = src[start + 1..]
        .chars()
        .next()
        .ok_or_else(|| anyhow::anyhow!("unterminated '\'' literal at byte {start}"))?;
    let after = start + 1 + ch.len_utf8();
    // Char literal: exactly one char, closed by `'` (`'a'`, `'_''`, `'é'`).
    if after < b.len() && b[after] == b'\'' {
        return Ok((Tok::Char(ch), after + 1));
    }
    // Lifetime: `'` followed by an identifier (`'static`).
    if ch.is_ascii_alphabetic() || ch == '_' {
        let mut i = start + 1;
        while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
            i += 1;
        }
        return Ok((Tok::Punct(&src[start..i]), i));
    }
    bail!("unrecognized '\'' literal at byte {start}");
}

/// Reads a numeric literal: decimal (`0.5`, `2.0`, `100`), hex (`0x654`),
/// or a leading `-` for negatives (`-1.0`). The `-` is only consumed when
/// a digit follows, so `2.0 / 3.0`'s division never misreads.
fn read_number(src: &str, start: usize) -> Result<(f64, usize)> {
    let b = src.as_bytes();
    let mut i = start;
    let mut negative = false;
    if b[i] == b'-' {
        negative = true;
        i += 1;
        if i >= b.len() || !b[i].is_ascii_digit() {
            bail!("'-' at byte {start} is not followed by a digit");
        }
    }
    let (n, next) = if i + 1 < b.len() && b[i] == b'0' && (b[i + 1] | 0x20) == b'x' {
        // Hex. The `0x` prefix is not part of the digits.
        let mut j = i + 2;
        while j < b.len() && b[j].is_ascii_hexdigit() {
            j += 1;
        }
        let v = u64::from_str_radix(&src[i + 2..j], 16)
            .with_context(|| format!("hex literal at byte {start}"))?;
        (v as f64, j)
    } else {
        // Decimal.
        let mut j = i;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j < b.len() && b[j] == b'.' {
            j += 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
        }
        let v: f64 = src[i..j]
            .parse()
            .with_context(|| format!("numeric literal at byte {start}"))?;
        (v, j)
    };
    Ok((if negative { -n } else { n }, next))
}

// ── Parser ───────────────────────────────────────────────────────────────

struct Parser<'a> {
    toks: &'a [Tok<'a>],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Tok<'a>> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Result<&'a Tok<'a>> {
        let t = self
            .toks
            .get(self.pos)
            .ok_or_else(|| anyhow::anyhow!("unexpected end of file while parsing"))?;
        self.pos += 1;
        Ok(t)
    }

    fn eat_punct(&mut self, p: &str) -> Result<()> {
        match self.next()? {
            Tok::Punct(s) if *s == p => Ok(()),
            other => bail!("expected `{p}`, found {other:?}"),
        }
    }

    fn eat_ident(&mut self, name: &str) -> Result<()> {
        match self.next()? {
            Tok::Ident(s) if *s == name => Ok(()),
            other => bail!("expected `{name}`, found {other:?}"),
        }
    }

    fn at_punct(&self, p: &str) -> bool {
        matches!(self.peek(), Some(Tok::Punct(s)) if *s == p)
    }

    fn at_ident(&self, name: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(s)) if *s == name)
    }

    /// Skips the file, collecting the SETTINGS array, the choice consts
    /// (including `numbers!` expansions), the `&str` consts, and
    /// `RENAMED_KEYS`. Everything else is skipped token-wise.
    fn parse_file(&mut self) -> Result<ParsedRegistry> {
        let mut choice_consts: BTreeMap<&'a str, Vec<ChoiceRecord>> = BTreeMap::new();
        let mut settings: Vec<SettingRecord> = Vec::new();
        let mut renamed_keys: Vec<(String, String)> = Vec::new();
        let mut seen_settings = false;

        // Pre-pass: collect `const NAME: &str = "…";` declarations so a
        // `When::Start(NAME)` can resolve its reason text. Order-independent
        // — the declaration may sit anywhere in the file — and strict on
        // shape, so other `const` declarations (choice consts, the
        // const-assert block `const _: () = { … };`) fall through.
        let mut str_consts: BTreeMap<&'a str, String> = BTreeMap::new();
        let mut i = 0;
        while i + 7 < self.toks.len() {
            if matches!(self.toks[i], Tok::Ident("const"))
                && matches!(self.toks[i + 1], Tok::Ident(_))
                && matches!(self.toks[i + 2], Tok::Punct(":"))
                && matches!(self.toks[i + 3], Tok::Punct("&"))
                && matches!(self.toks[i + 4], Tok::Ident("str"))
                && matches!(self.toks[i + 5], Tok::Punct("="))
                && matches!(self.toks[i + 6], Tok::Str(_))
                && matches!(self.toks[i + 7], Tok::Punct(";"))
            {
                if let (Tok::Ident(name), Tok::Str(value)) = (&self.toks[i + 1], &self.toks[i + 6])
                {
                    str_consts.insert(name, value.clone());
                }
                i += 8;
            } else {
                i += 1;
            }
        }

        while self.peek().is_some() {
            // `pub const SETTINGS: &[Setting] = &[ … ];`
            if self.at_ident("pub")
                && matches!(self.toks.get(self.pos + 1), Some(Tok::Ident("const")))
                && matches!(self.toks.get(self.pos + 2), Some(Tok::Ident("SETTINGS")))
            {
                self.pos += 3;
                self.eat_punct(":")?;
                self.eat_punct("&")?;
                self.eat_punct("[")?;
                self.eat_ident("Setting")?;
                self.eat_punct("]")?;
                self.eat_punct("=")?;
                self.eat_punct("&")?;
                self.eat_punct("[")?;
                settings = self.parse_settings_array(&choice_consts, &str_consts)?;
                self.eat_punct("]")?;
                self.eat_punct(";")?;
                seen_settings = true;
                continue;
            }
            // `pub const RENAMED_KEYS: &[(&str, &str)] = &[ … ];`
            if self.at_ident("pub")
                && matches!(self.toks.get(self.pos + 1), Some(Tok::Ident("const")))
                && matches!(
                    self.toks.get(self.pos + 2),
                    Some(Tok::Ident("RENAMED_KEYS"))
                )
            {
                self.pos += 3;
                self.eat_punct(":")?;
                self.eat_punct("&")?;
                self.eat_punct("[")?;
                self.eat_punct("(")?;
                self.eat_punct("&")?;
                self.eat_ident("str")?;
                self.eat_punct(",")?;
                self.eat_punct("&")?;
                self.eat_ident("str")?;
                self.eat_punct(")")?;
                self.eat_punct("]")?;
                self.eat_punct("=")?;
                self.eat_punct("&")?;
                self.eat_punct("[")?;
                loop {
                    if self.at_punct("]") {
                        break;
                    }
                    self.eat_punct("(")?;
                    let old = self.expect_str()?;
                    self.eat_punct(",")?;
                    let new = self.expect_str()?;
                    self.eat_punct(")")?;
                    renamed_keys.push((old, new));
                    if self.at_punct(",") {
                        self.pos += 1;
                    }
                }
                self.eat_punct("]")?;
                self.eat_punct(";")?;
                continue;
            }
            // `const NAME: &[Choice] = …;` — a choice constant. The type
            // shape is required so other `const` declarations (e.g. the
            // const-assert block `const _: () = { … };`) fall through to
            // the token-wise skip instead of erroring here.
            if self.at_ident("const")
                && matches!(self.toks.get(self.pos + 1), Some(Tok::Ident(_)))
                && matches!(self.toks.get(self.pos + 2), Some(Tok::Punct(":")))
                && matches!(self.toks.get(self.pos + 3), Some(Tok::Punct("&")))
                && matches!(self.toks.get(self.pos + 4), Some(Tok::Punct("[")))
                && matches!(self.toks.get(self.pos + 5), Some(Tok::Ident("Choice")))
                && matches!(self.toks.get(self.pos + 6), Some(Tok::Punct("]")))
            {
                let name = match &self.toks[self.pos + 1] {
                    Tok::Ident(s) => *s,
                    _ => unreachable!("checked above"),
                };
                self.pos += 2;
                self.eat_punct(":")?;
                self.eat_punct("&")?;
                self.eat_punct("[")?;
                self.eat_ident("Choice")?;
                self.eat_punct("]")?;
                self.eat_punct("=")?;
                let choices = self.parse_choice_expr(&choice_consts)?;
                self.eat_punct(";")?;
                choice_consts.insert(name, choices);
                continue;
            }
            // Everything else: skip the token.
            self.pos += 1;
        }

        if !seen_settings {
            bail!("no `pub const SETTINGS` array found in the file");
        }
        Ok(ParsedRegistry {
            settings,
            renamed_keys,
        })
    }

    fn expect_str(&mut self) -> Result<String> {
        match self.next()? {
            Tok::Str(s) => Ok(s.clone()),
            other => bail!("expected a string, found {other:?}"),
        }
    }

    /// Parses the `&[ … ]` body of the SETTINGS array into records.
    fn parse_settings_array(
        &mut self,
        choice_consts: &BTreeMap<&'a str, Vec<ChoiceRecord>>,
        str_consts: &BTreeMap<&'a str, String>,
    ) -> Result<Vec<SettingRecord>> {
        let mut out = Vec::new();
        loop {
            if self.at_punct("]") {
                break;
            }
            if self.at_ident("Setting")
                && self
                    .toks
                    .get(self.pos + 1)
                    .is_some_and(|t| matches!(t, Tok::Punct("{")))
            {
                let setting = self.parse_setting_literal(choice_consts, str_consts)?;
                if setting.page != CONTROLLER_PAGE {
                    out.push(setting);
                }
            } else if self.at_ident("untested") || self.at_ident("picture") || self.at_ident("fov")
            {
                out.push(self.parse_helper_entry(choice_consts, str_consts)?);
            } else {
                bail!(
                    "off-shape SETTINGS entry at token {}: expected `Setting {{ … }}`, \
                     `untested(…)`, `picture(…)` or `fov(…)`, found {:?}",
                    self.pos,
                    self.peek()
                );
            }
            // Trailing comma between entries.
            if self.at_punct(",") {
                self.pos += 1;
            }
        }
        Ok(out)
    }

    /// Parses a full `Setting { … }` literal. Field order is the literal's
    /// own (key, page, label, about, target, choices, when, env); the
    /// parser accepts any order and requires all eight fields.
    fn parse_setting_literal(
        &mut self,
        choice_consts: &BTreeMap<&'a str, Vec<ChoiceRecord>>,
        str_consts: &BTreeMap<&'a str, String>,
    ) -> Result<SettingRecord> {
        self.eat_ident("Setting")?;
        self.eat_punct("{")?;
        let mut key: Option<String> = None;
        let mut page: Option<String> = None;
        let mut label: Option<String> = None;
        let mut about: Option<String> = None;
        let mut target: Option<(String, bool, bool)> = None;
        let mut choices: Option<Vec<ChoiceRecord>> = None;
        let mut when: Option<WhenRecord> = None;
        let mut env: Option<Option<String>> = None;

        loop {
            if self.at_punct("}") {
                break;
            }
            match self.next()? {
                Tok::Ident("key") => {
                    self.eat_punct(":")?;
                    key = Some(self.expect_str()?);
                }
                Tok::Ident("page") => {
                    self.eat_punct(":")?;
                    self.eat_ident("Page")?;
                    self.eat_punct("::")?;
                    page = Some(match self.next()? {
                        Tok::Ident("Picture") => "picture".to_string(),
                        Tok::Ident("Untested") => "untested".to_string(),
                        Tok::Ident("Controller") => CONTROLLER_PAGE.to_string(),
                        other => bail!("off-shape Page variant: {other:?}"),
                    });
                }
                Tok::Ident("label") => {
                    self.eat_punct(":")?;
                    label = Some(self.expect_str()?);
                }
                Tok::Ident("about") => {
                    self.eat_punct(":")?;
                    about = Some(self.expect_str()?);
                }
                Tok::Ident("target") => {
                    self.eat_punct(":")?;
                    target = Some(self.parse_target()?);
                }
                Tok::Ident("choices") => {
                    self.eat_punct(":")?;
                    choices = Some(self.parse_choices(choice_consts)?);
                }
                Tok::Ident("when") => {
                    self.eat_punct(":")?;
                    when = Some(self.parse_when(str_consts)?);
                }
                Tok::Ident("env") => {
                    self.eat_punct(":")?;
                    env = Some(self.parse_env()?);
                }
                other => bail!("off-shape field in a Setting literal: {other:?}"),
            }
            if self.at_punct(",") {
                self.pos += 1;
            }
        }
        self.eat_punct("}")?;

        let (key, page, label, about, target, choices, when, env) = (
            key.ok_or_else(|| anyhow::anyhow!("Setting literal missing `key`"))?,
            page.ok_or_else(|| anyhow::anyhow!("Setting literal missing `page`"))?,
            label.ok_or_else(|| anyhow::anyhow!("Setting literal missing `label`"))?,
            about.ok_or_else(|| anyhow::anyhow!("Setting literal missing `about`"))?,
            target.ok_or_else(|| anyhow::anyhow!("Setting literal missing `target`"))?,
            choices.ok_or_else(|| anyhow::anyhow!("Setting literal missing `choices`"))?,
            when.ok_or_else(|| anyhow::anyhow!("Setting literal missing `when`"))?,
            env.ok_or_else(|| anyhow::anyhow!("Setting literal missing `env`"))?,
        );
        Ok(SettingRecord {
            key,
            label,
            about,
            page,
            target: target.0,
            at_launch: target.1,
            upscaler_scale: target.2,
            choices,
            when,
            env,
        })
    }

    /// Parses a single-line helper entry: `untested(…)`, `picture(…)` or
    /// `fov(…)`. All three build a Setting with `env: None`; `untested`
    /// and `picture` take `(key, label, about, at, kind, choices, when)`
    /// (target = `field(at, kind)`), `fov` takes `(key, label, about, view)`
    /// (target = `Target::Fov(view)`, choices = FOV, when = Now).
    fn parse_helper_entry(
        &mut self,
        choice_consts: &BTreeMap<&'a str, Vec<ChoiceRecord>>,
        str_consts: &BTreeMap<&'a str, String>,
    ) -> Result<SettingRecord> {
        let name = match self.next()? {
            Tok::Ident(s) => *s,
            other => bail!("off-shape SETTINGS entry: {other:?}"),
        };
        self.eat_punct("(")?;
        let key = self.expect_str()?;
        self.eat_punct(",")?;
        let label = self.expect_str()?;
        self.eat_punct(",")?;
        let about = self.expect_str()?;
        self.eat_punct(",")?;

        let (target, page, choices, when) = match name {
            "untested" | "picture" => {
                // `at` (a number, hex or decimal) then `Kind::…`.
                let at = match self.next()? {
                    Tok::Num(n) => *n,
                    other => bail!("off-shape `at` in {name}(...): {other:?}"),
                };
                self.eat_punct(",")?;
                self.eat_ident("Kind")?;
                self.eat_punct("::")?;
                let kind = match self.next()? {
                    Tok::Ident(s) => *s,
                    other => bail!("off-shape Kind in {name}(...): {other:?}"),
                };
                let _ = (at, kind); // shape only; the flag below is what matters
                self.eat_punct(",")?;
                let choices = self.parse_choices(choice_consts)?;
                self.eat_punct(",")?;
                let when = self.parse_when(str_consts)?;
                (
                    "Field".to_string(),
                    if name == "untested" {
                        "untested"
                    } else {
                        "picture"
                    }
                    .to_string(),
                    choices,
                    when,
                )
            }
            "fov" => {
                // `FovView::…` — the view is inert for the editor surface.
                self.eat_ident("FovView")?;
                self.eat_punct("::")?;
                match self.next()? {
                    Tok::Ident(_) => {}
                    other => bail!("off-shape FovView in fov(...): {other:?}"),
                }
                (
                    "Fov".to_string(),
                    "picture".to_string(),
                    choice_consts
                        .get("FOV")
                        .cloned()
                        .ok_or_else(|| anyhow::anyhow!("fov(...) needs the FOV choice const"))?,
                    WhenRecord::Now,
                )
            }
            other => bail!("off-shape SETTINGS entry helper: {other}"),
        };
        self.eat_punct(")")?;
        Ok(SettingRecord {
            key,
            label,
            about,
            page,
            target,
            at_launch: false,
            upscaler_scale: false,
            choices,
            when,
            env: None,
        })
    }

    /// Parses a `target:` value. Shape-based classification:
    /// - `field(0x…, Kind::…)` and `Target::Field { … }` → "Field"
    /// - `Target::OutputSize { … }` → "OutputSize", at_launch = true
    /// - `Target::UpscalerScale` → "UpscalerScale", upscaler_scale = true
    /// - `Target::Variant`, `Target::Variant { … }`, `Target::Variant(…)`
    ///   → the variant name; everything else generic.
    fn parse_target(&mut self) -> Result<(String, bool, bool)> {
        if self.at_ident("field") {
            self.pos += 1;
            self.eat_punct("(")?;
            match self.next()? {
                Tok::Num(_) => {}
                other => bail!("off-shape offset in field(...): {other:?}"),
            }
            self.eat_punct(",")?;
            self.eat_ident("Kind")?;
            self.eat_punct("::")?;
            match self.next()? {
                Tok::Ident(_) => {}
                other => bail!("off-shape Kind in field(...): {other:?}"),
            }
            self.eat_punct(")")?;
            return Ok(("Field".to_string(), false, false));
        }
        self.eat_ident("Target")?;
        self.eat_punct("::")?;
        let variant = match self.next()? {
            Tok::Ident(s) => *s,
            other => bail!("off-shape Target variant: {other:?}"),
        };
        let mut at_launch = false;
        let mut upscaler_scale = false;
        if self.at_punct("{") {
            // Struct variant: skip its fields (shape only).
            self.pos += 1;
            let mut depth = 1;
            while depth > 0 {
                match self.next()? {
                    Tok::Punct("{") => depth += 1,
                    Tok::Punct("}") => depth -= 1,
                    _ => {}
                }
            }
        } else if self.at_punct("(") {
            // Tuple variant: skip its argument, which may contain nested
            // paths (`ScreenEffect::DepthOfField`, `Stick::Left`).
            self.pos += 1;
            let mut depth = 1;
            while depth > 0 {
                match self.next()? {
                    Tok::Punct("(") => depth += 1,
                    Tok::Punct(")") => depth -= 1,
                    _ => {}
                }
            }
        }
        if variant == "OutputSize" {
            at_launch = true;
        }
        if variant == "UpscalerScale" {
            upscaler_scale = true;
        }
        Ok((variant.to_string(), at_launch, upscaler_scale))
    }

    /// Parses a `choices:` value: an inline `&[ … ]`, a bare const ref
    /// (`SWITCH`, `HDR_PEAKS`, …), or `numbers![ … ]`.
    fn parse_choices(
        &mut self,
        choice_consts: &BTreeMap<&'a str, Vec<ChoiceRecord>>,
    ) -> Result<Vec<ChoiceRecord>> {
        if self.at_ident("numbers") {
            self.pos += 1;
            self.eat_punct("!")?;
            self.eat_punct("[")?;
            let mut out = Vec::new();
            loop {
                if self.at_punct("]") {
                    break;
                }
                match self.next()? {
                    Tok::Num(n) => out.push(ChoiceRecord {
                        text: format_number(*n),
                        value: *n,
                    }),
                    other => bail!("off-shape number in numbers![…]: {other:?}"),
                }
                if self.at_punct(",") {
                    self.pos += 1;
                }
            }
            self.eat_punct("]")?;
            return Ok(out);
        }
        if self.at_punct("&") {
            self.pos += 1;
            self.eat_punct("[")?;
            let mut out = Vec::new();
            loop {
                if self.at_punct("]") {
                    break;
                }
                out.push(self.parse_choice(choice_consts)?);
                if self.at_punct(",") {
                    self.pos += 1;
                }
            }
            self.eat_punct("]")?;
            return Ok(out);
        }
        // Bare const reference.
        match self.next()? {
            Tok::Ident(name) => choice_consts
                .get(name)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("unknown choice const `{name}`")),
            other => bail!("off-shape choices value: {other:?}"),
        }
    }

    /// Parses one choice element: either a `c(text, value)` call (the value
    /// may be a literal, an arithmetic expression (`2.0 / 3.0`), `size(w, h)`,
    /// or any of those with an `as <type>` cast), or an indexed reference into
    /// an earlier choice const (`PANEL_KEYS[0]`), which picks that const's
    /// element at the given index.
    fn parse_choice(
        &mut self,
        choice_consts: &BTreeMap<&'a str, Vec<ChoiceRecord>>,
    ) -> Result<ChoiceRecord> {
        // An indexed const reference (`NAME[i]`) — any identifier that is not
        // the `c` helper.
        if matches!(self.peek(), Some(Tok::Ident(s)) if *s != "c") {
            let name = match self.next()? {
                Tok::Ident(s) => *s,
                other => bail!("off-shape choice element: {other:?}"),
            };
            self.eat_punct("[")?;
            let index = self.expect_num()?;
            self.eat_punct("]")?;
            let arr = choice_consts
                .get(name)
                .ok_or_else(|| anyhow::anyhow!("unknown choice const `{name}`"))?;
            if index.fract() != 0.0 || index < 0.0 {
                bail!("choice index {index} in `{name}[…]` is not a whole, non-negative number");
            }
            let idx = index as usize;
            arr.get(idx).cloned().ok_or_else(|| {
                anyhow::anyhow!("choice const `{name}` has no element at index {idx}")
            })
        } else {
            self.eat_ident("c")?;
            self.eat_punct("(")?;
            let text = self.expect_str()?;
            self.eat_punct(",")?;
            let value = self.parse_f64_expr()?;
            self.eat_punct(")")?;
            Ok(ChoiceRecord { text, value })
        }
    }

    /// Parses an f64 value expression: a literal, `size(w, h)`
    /// (= w*65536 + h), `a / b` division, or any of those followed by an
    /// `as <type>` cast (e.g. `0x70 as f64` in the overlay key table). The
    /// cast's type is inert for the editor surface — only the numeric value
    /// matters — so it is consumed and discarded.
    fn parse_f64_expr(&mut self) -> Result<f64> {
        let value = if self.at_ident("size") {
            self.pos += 1;
            self.eat_punct("(")?;
            let w = self.expect_num()?;
            self.eat_punct(",")?;
            let h = self.expect_num()?;
            self.eat_punct(")")?;
            w * 65536.0 + h
        } else {
            let first = self.expect_num()?;
            if self.at_punct("/") {
                self.pos += 1;
                let second = self.expect_num()?;
                if second == 0.0 {
                    bail!("division by zero in a choice value");
                }
                first / second
            } else {
                first
            }
        };
        if self.at_ident("as") {
            self.pos += 1;
            match self.next()? {
                Tok::Ident(_) => {}
                other => bail!("off-shape cast type after `as` in a choice value: {other:?}"),
            }
        }
        Ok(value)
    }

    fn expect_num(&mut self) -> Result<f64> {
        match self.next()? {
            Tok::Num(n) => Ok(*n),
            other => bail!("expected a number, found {other:?}"),
        }
    }

    /// Parses a `when:` value: `When::Now`, `When::Reset`, or
    /// `When::Start("reason")` — where the reason may also be a `&str`
    /// const name the file declares (`When::Start(BUILT_AT_START)`), which
    /// resolves to the const's text via [`Self::parse_file`]'s pre-pass.
    fn parse_when(&mut self, str_consts: &BTreeMap<&'a str, String>) -> Result<WhenRecord> {
        self.eat_ident("When")?;
        self.eat_punct("::")?;
        match self.next()? {
            Tok::Ident("Now") => Ok(WhenRecord::Now),
            Tok::Ident("Reset") => Ok(WhenRecord::Reset),
            Tok::Ident("Start") => {
                self.eat_punct("(")?;
                let reason = match self.next()? {
                    Tok::Str(s) => s.clone(),
                    Tok::Ident(name) => match str_consts.get(name) {
                        Some(value) => value.clone(),
                        None => bail!(
                            "`When::Start({name})` names a `&str` const the file never declares"
                        ),
                    },
                    other => bail!(
                        "expected a string or a `&str` const in `When::Start`, found {other:?}"
                    ),
                };
                self.eat_punct(")")?;
                Ok(WhenRecord::Start(reason))
            }
            other => bail!("off-shape When variant: {other:?}"),
        }
    }

    /// Parses an `env:` value: `Some("LARP_…")` or `None`.
    fn parse_env(&mut self) -> Result<Option<String>> {
        match self.next()? {
            Tok::Ident("Some") => {
                self.eat_punct("(")?;
                let s = self.expect_str()?;
                self.eat_punct(")")?;
                Ok(Some(s))
            }
            Tok::Ident("None") => Ok(None),
            other => bail!("off-shape env value: {other:?}"),
        }
    }

    /// Parses the right-hand side of a choice-const definition: either a
    /// `&[ … ]` of `c(...)` calls or a `numbers![ … ]` expansion.
    fn parse_choice_expr(
        &mut self,
        choice_consts: &BTreeMap<&'a str, Vec<ChoiceRecord>>,
    ) -> Result<Vec<ChoiceRecord>> {
        // A const may reference an earlier const (none do today, but the
        // shape allows it): resolve bare idents through the map.
        if self.at_ident("numbers") {
            self.pos += 1;
            self.eat_punct("!")?;
            self.eat_punct("[")?;
            let mut out = Vec::new();
            loop {
                if self.at_punct("]") {
                    break;
                }
                match self.next()? {
                    Tok::Num(n) => out.push(ChoiceRecord {
                        text: format_number(*n),
                        value: *n,
                    }),
                    other => bail!("off-shape number in numbers![…]: {other:?}"),
                }
                if self.at_punct(",") {
                    self.pos += 1;
                }
            }
            self.eat_punct("]")?;
            return Ok(out);
        }
        if self.at_punct("&") {
            self.pos += 1;
            self.eat_punct("[")?;
            let mut out = Vec::new();
            loop {
                if self.at_punct("]") {
                    break;
                }
                out.push(self.parse_choice(choice_consts)?);
                if self.at_punct(",") {
                    self.pos += 1;
                }
            }
            self.eat_punct("]")?;
            return Ok(out);
        }
        match self.next()? {
            Tok::Ident(name) => choice_consts
                .get(name)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("unknown choice const `{name}`")),
            other => bail!("off-shape choice-const value: {other:?}"),
        }
    }
}

/// Formats a whole number for `numbers!`'s `stringify!` text: `400` →
/// "400", never `400.0`. All `numbers!` literals are integers.
fn format_number(n: f64) -> String {
    if n == n.trunc() && n.is_finite() {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

// ── Diff engine ──────────────────────────────────────────────────────────

/// One setting that changed between the vendored and upstream registries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingChange {
    pub key: String,
    pub before: SettingRecord,
    pub after: SettingRecord,
    /// Which fields differ (for the UI's summary line).
    pub fields: Vec<String>,
}

/// The vendored-vs-upstream diff over the full parsed registries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegistryDiff {
    /// Settings upstream added.
    pub added: Vec<SettingRecord>,
    /// Settings upstream removed.
    pub removed: Vec<SettingRecord>,
    /// Settings whose fields changed.
    pub changed: Vec<SettingChange>,
    /// LARPCity renamed-key pairs that differ (old, current).
    pub renamed_added: Vec<(String, String)>,
    pub renamed_removed: Vec<(String, String)>,
}

impl RegistryDiff {
    /// Whether anything at all differs.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.changed.is_empty()
            && self.renamed_added.is_empty()
            && self.renamed_removed.is_empty()
    }
}

/// Diffs the vendored registry (parsed the same way) against the upstream
/// one, over the full parsed registries — key order follows the vendored
/// order, then upstream-only additions.
pub fn diff_registries(vendored: &ParsedRegistry, upstream: &ParsedRegistry) -> RegistryDiff {
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut changed = Vec::new();

    let vendored_by_key: BTreeMap<&str, &SettingRecord> = vendored
        .settings
        .iter()
        .map(|s| (s.key.as_str(), s))
        .collect();
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();

    for up in &upstream.settings {
        seen.insert(&up.key);
        match vendored_by_key.get(up.key.as_str()) {
            None => added.push(up.clone()),
            Some(before) => {
                let fields = changed_fields(before, up);
                if !fields.is_empty() {
                    changed.push(SettingChange {
                        key: up.key.clone(),
                        before: (*before).clone(),
                        after: up.clone(),
                        fields,
                    });
                }
            }
        }
    }
    for v in &vendored.settings {
        if !seen.contains(v.key.as_str()) {
            removed.push(v.clone());
        }
    }

    let (renamed_added, renamed_removed) =
        diff_renamed(&vendored.renamed_keys, &upstream.renamed_keys);

    RegistryDiff {
        added,
        removed,
        changed,
        renamed_added,
        renamed_removed,
    }
}

/// A renamed-key pair: (old, new).
type RenamedPair = (String, String);

fn diff_renamed(
    vendored: &[(String, String)],
    upstream: &[(String, String)],
) -> (Vec<RenamedPair>, Vec<RenamedPair>) {
    let vset: BTreeMap<&str, &String> = vendored.iter().map(|(o, n)| (o.as_str(), n)).collect();
    let uset: BTreeMap<&str, &String> = upstream.iter().map(|(o, n)| (o.as_str(), n)).collect();
    let added: Vec<RenamedPair> = upstream
        .iter()
        .filter(|(o, n)| {
            vset.get(o.as_str())
                .is_none_or(|old| old.as_str() != n.as_str())
        })
        .cloned()
        .collect();
    let removed: Vec<RenamedPair> = vendored
        .iter()
        .filter(|(o, _)| !uset.contains_key(o.as_str()))
        .cloned()
        .collect();
    (added, removed)
}

/// Which fields of two records differ, in a stable order.
fn changed_fields(before: &SettingRecord, after: &SettingRecord) -> Vec<String> {
    let mut fields = Vec::new();
    if before.label != after.label {
        fields.push("label".to_string());
    }
    if before.about != after.about {
        fields.push("about".to_string());
    }
    if before.page != after.page {
        fields.push("page".to_string());
    }
    if before.target != after.target {
        fields.push("target".to_string());
    }
    if before.choices != after.choices {
        fields.push("choices".to_string());
    }
    if before.when != after.when {
        fields.push("when".to_string());
    }
    if before.env != after.env {
        fields.push("env".to_string());
    }
    fields
}

// ── Persistence (override store) ─────────────────────────────────────────

/// The persisted override store: one entry per runner, keyed by the
/// runner's serde id ("vodka"/"larpmorebetter"/"larpcity"). When an entry
/// is present it fully replaces that runner's vendored registry. The values
/// are `Arc` so [`override_for`] hands out a cheap clone; serde serializes
/// `Arc<T>` transparently, so the on-disk shape is unchanged.
pub type OverrideStore = BTreeMap<String, Arc<RunnerOverride>>;

/// The on-disk file name, in [`crate::data_home`].
const OVERRIDE_FILE: &str = "registry-overrides.json";

/// Test-only override for [`override_path`], set once per test binary by
/// [`set_test_override_path`]. `None` in production and in any test that
/// hasn't asked for isolation.
#[cfg(test)]
static TEST_OVERRIDE_PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

#[cfg(test)]
pub(crate) fn set_test_override_path(path: PathBuf) {
    let _ = TEST_OVERRIDE_PATH.set(path);
}

/// The override file's path.
fn override_path() -> PathBuf {
    #[cfg(test)]
    if let Some(p) = TEST_OVERRIDE_PATH.get() {
        return p.clone();
    }
    crate::data_home::dir().join(OVERRIDE_FILE)
}

/// Reads the persisted override store. A missing file is an empty store
/// (no overrides); a corrupt one is an error the caller reports — the app
/// then falls back to the vendored registries for this session.
fn load_overrides() -> Result<OverrideStore> {
    let path = override_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(OverrideStore::new()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    serde_json::from_str(&text)
        .with_context(|| format!("parsing {} — the override store is corrupt", path.display()))
}

/// Persists the override store atomically (tmp + rename, via
/// [`crate::store_util::write_atomic`]).
fn save_overrides(store: &OverrideStore) -> Result<()> {
    let path = override_path();
    let bytes = serde_json::to_vec_pretty(store).context("the override store must serialize")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    crate::store_util::write_atomic(&path, &bytes)
}

// ── Process-global slots ─────────────────────────────────────────────────

/// The active override store, loaded from disk at startup (or lazily on
/// first access) and replaced by `apply_registry_update`. `None` until
/// loaded; poison recovery via `into_inner()`, matching `lock_app` style.
static OVERRIDE_STORE: RwLock<Option<Arc<OverrideStore>>> = RwLock::new(None);

/// The parsed upstream registry waiting to be applied, per runner serde
/// id: `check_registry_update` caches it, `apply_registry_update` persists
/// it. "Review what you applied" — apply never re-fetches.
static PENDING_CHECK: RwLock<BTreeMap<String, PendingCheck>> = RwLock::new(BTreeMap::new());

/// One runner's cached check result.
#[derive(Clone, Debug)]
pub struct PendingCheck {
    pub source_url: String,
    pub fetched_at: String,
    pub registry: ParsedRegistry,
}

fn lock_store() -> std::sync::RwLockReadGuard<'static, Option<Arc<OverrideStore>>> {
    OVERRIDE_STORE.read().unwrap_or_else(|e| e.into_inner())
}

fn lock_pending() -> std::sync::RwLockWriteGuard<'static, BTreeMap<String, PendingCheck>> {
    PENDING_CHECK.write().unwrap_or_else(|e| e.into_inner())
}

/// Ensures the override store is loaded from disk (once), returning a
/// clone of the current store.
fn overrides() -> OverrideStore {
    let guard = lock_store();
    if let Some(store) = guard.as_ref() {
        return store.as_ref().clone();
    }
    drop(guard);
    // Load once under the write lock; a failed load yields an empty store
    // (the vendored registries stay in effect) and is reported by the
    // caller that triggered it, not silently swallowed here.
    let mut guard = OVERRIDE_STORE.write().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let store = load_overrides().unwrap_or_default();
        *guard = Some(Arc::new(store));
    }
    guard.as_ref().expect("just set").as_ref().clone()
}

/// Replaces the active override store.
#[cfg(test)]
pub(crate) fn set_overrides(store: OverrideStore) {
    let mut guard = OVERRIDE_STORE.write().unwrap_or_else(|e| e.into_inner());
    *guard = Some(Arc::new(store));
    drop(guard);
    // `settings_ini::ini_settings` caches its per-runner result keyed on
    // nothing but this override and the (immutable) vendored registries —
    // drop its cache so the next call sees the new override.
    crate::settings_ini::invalidate_ini_settings_cache();
}

/// Persists one runner's checked registry as the active override AND swaps the
/// in-memory store, in ONE atomic critical section: clone the current store,
/// insert this runner's override, write it to disk, and swap memory — all
/// under the `OVERRIDE_STORE` write lock. This closes the lost-update race
/// between the manual apply path ([`crate::commands::apply_registry_update`])
/// and the background auto-apply path ([`crate::layer_freshness`]): both used
/// to clone the same base store, each insert their own runner's override, and
/// last-writer-wins on disk AND memory — a lost *manual* apply does not
/// self-heal (the UI reported success, the override was gone). Holding the
/// write lock across the disk write serializes the two apply paths; the lock
/// is only contended by other override operations (rare), so the brief block
/// of override readers during the write is acceptable. Returns the new store.
/// The disk write is real I/O — the caller runs this off the App lock (same
/// discipline as the ini/config saves).
pub fn persist_override(runner: LayerId, check: PendingCheck) -> Result<OverrideStore> {
    let mut guard = OVERRIDE_STORE.write().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let store = load_overrides().unwrap_or_default();
        *guard = Some(Arc::new(store));
    }
    let mut store = guard.as_ref().expect("just set").as_ref().clone();
    store.insert(
        runner_id(runner).to_string(),
        Arc::new(RunnerOverride {
            source_url: check.source_url,
            fetched_at: check.fetched_at,
            settings: check.registry.settings,
            renamed_keys: check.registry.renamed_keys,
        }),
    );
    save_overrides(&store)?;
    *guard = Some(Arc::new(store.clone()));
    drop(guard);
    // `settings_ini::ini_settings` caches its per-runner result keyed on
    // nothing but this override and the (immutable) vendored registries —
    // drop its cache so the next call sees the new override.
    crate::settings_ini::invalidate_ini_settings_cache();
    Ok(store)
}

/// The active override for one runner, if one is set. Loads the store from
/// disk on first access (a failed load yields `None` — the vendored
/// registries stay in effect). [`crate::settings_ini`] dispatches to this
/// instead of the vendored snapshot.
pub fn override_for(runner: LayerId) -> Option<Arc<RunnerOverride>> {
    let store = overrides();
    store.get(runner_id(runner)).cloned()
}

/// Caches one runner's check result.
pub fn cache_pending_check(runner: LayerId, check: PendingCheck) {
    let mut guard = lock_pending();
    guard.insert(runner_id(runner).to_string(), check);
}

/// Takes one runner's cached check result (apply consumes it).
pub fn take_pending_check(runner: LayerId) -> Option<PendingCheck> {
    let mut guard = lock_pending();
    guard.remove(&runner_id(runner).to_string())
}

/// Whether a check is pending for one runner (apply requires it).
pub fn has_pending_check(runner: LayerId) -> bool {
    lock_pending().contains_key(&runner_id(runner).to_string())
}

// ── LayerId serde id ──────────────────────────────────────────────────────

/// The runner's serde id ("vodka"/"larpmorebetter"/"larpcity") — the key
/// shape the persisted override map uses. `LayerId` serializes as this bare
/// id string, so this mirrors what serde emits; pinned against the real
/// serde output by `runner::tests::descriptor_ids_match_the_serde_wire_tokens`.
fn runner_id(runner: LayerId) -> &'static str {
    runner.descriptor().id
}

// ── Vendored registries, parsed the same way ─────────────────────────────

/// Parses the vendored registry for one runner, for the diff baseline and
/// the parser's equivalence tests. The vendored files already carry
/// scrubbed text, so they are parsed WITHOUT re-scrubbing. The text itself
/// is the descriptor's own [`crate::runner::LayerDescriptor::settings_source`]
/// — a lookup, not a match, so a new layer needs only a new descriptor.
pub fn vendored_registry(runner: LayerId) -> Result<ParsedRegistry> {
    parse_settings(runner.descriptor().settings_source)
}

/// The diff baseline for a runner's upstream check: the active override when
/// one is set (the user is already on it, so the diff shows what's new since
/// the last apply and the freshness badge goes quiet instead of re-reporting
/// the same drift), else the vendored registry, else an empty registry for a
/// runtime layer that ships none (`settings_source` is empty — see
/// [`crate::runtime_registry`]), so the first check reads every upstream
/// setting as added instead of failing on the missing baseline. The empty arm
/// mirrors `settings_ini::active_registry`; a built-in's parse failure is still
/// an error.
pub fn baseline_registry(runner: LayerId) -> Result<ParsedRegistry> {
    baseline_from_override(runner, override_for(runner))
}

/// The baseline decision, split out from [`baseline_registry`] so the
/// override-aware branch is testable without mutating the process-global
/// override store — libtest runs tests in parallel, and a shared static would
/// race a concurrent `set_overrides`. [`baseline_registry`] is the disk-aware
/// entry point; this is the pure decision it delegates to.
fn baseline_from_override(
    runner: LayerId,
    ovr: Option<Arc<RunnerOverride>>,
) -> Result<ParsedRegistry> {
    if let Some(ovr) = ovr {
        return Ok(ParsedRegistry {
            settings: ovr.settings.clone(),
            renamed_keys: ovr.renamed_keys.clone(),
        });
    }
    if runner.descriptor().settings_source.is_empty() {
        return Ok(ParsedRegistry {
            settings: Vec::new(),
            renamed_keys: Vec::new(),
        });
    }
    vendored_registry(runner)
}

// ── Tests ─────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::vendor::{
        larp_more_better_settings_registry as lmb, larp_settings_registry as larp,
        settings_registry as vodka,
    };
    use std::fmt::Debug;

    /// The Debug form of an enum value, cut to its variant name:
    /// `Field { at: 1180, kind: U32 }` → `Field`,
    /// `ScreenEffect(DepthOfField)` → `ScreenEffect`, `UpscalerScale` →
    /// `UpscalerScale`.
    fn variant_name<T: Debug>(value: &T) -> String {
        let text = format!("{value:?}");
        let end = text.find([' ', '(']).unwrap_or(text.len());
        text[..end].to_string()
    }

    fn page_name(page: &impl Debug) -> &'static str {
        match variant_name(page).as_str() {
            "Picture" => "picture",
            "Untested" => "untested",
            other => unreachable!("off-shape Page variant {other}"),
        }
    }

    // -- Parser equivalence against the vendored registries ----------------
    //
    // The parser must reproduce the vendored registries exactly: same
    // settings, same order, same choices (text and value, bit-for-bit),
    // same pages, targets, when, env, and the same at_launch/upscaler_scale
    // flags the vendored methods compute. Any drift here means the parser
    // misreads the file shape, and the check would fail safe to vendored.

    /// VODKA's list has a page of what the controller's buttons do. The
    /// graphics settings around it still have to come through.
    #[test]
    fn controller_options_are_left_out() {
        let setting = |key: &str, page: &str, target: &str| {
            format!(
                "Setting {{ key: \"{key}\", page: Page::{page}, label: \"L\", about: \"A\", \
                 target: {target}, choices: SWITCH, when: When::Now, env: None }},"
            )
        };
        let text = format!(
            "const SWITCH: &[Choice] = &[c(\"off\", 0.0), c(\"on\", 1.0)];
             pub const SETTINGS: &[Setting] = &[ {} {} {} ];",
            setting("hdr", "Picture", "field(0x10, Kind::Bool)"),
            setting(
                "controller_light_bar",
                "Controller",
                "Target::Controller(ControllerOption::LightBar)"
            ),
            setting("map_msaa", "Untested", "field(0x14, Kind::Bool)"),
        );
        let keys: Vec<_> = parse_settings(&text)
            .unwrap()
            .settings
            .into_iter()
            .map(|s| s.key)
            .collect();
        assert_eq!(keys, ["hdr", "map_msaa"]);
    }

    /// Upstream moved some `When::Start` reasons from string literals to
    /// named `&str` consts (`When::Start(BUILT_AT_START)`) — the parser
    /// resolves the const's text, whether the declaration sits before or
    /// after the SETTINGS array.
    #[test]
    fn when_start_resolves_a_str_const() {
        let text = r#"
            const BUILT_AT_START: &str = "the title makes its queues once, at start";
            const SWITCH: &[Choice] = &[c("off", 0.0), c("on", 1.0)];
            pub const SETTINGS: &[Setting] = &[
                Setting { key: "tessellation", page: Page::Untested, label: "Tessellation",
                          about: "Tessellation level.", target: field(0x4d0, Kind::I32),
                          choices: SWITCH, when: When::Start(BUILT_AT_START), env: None },
                untested("rt_shadows", "RT shadows", "Ray-traced shadows.", 0x588, Kind::I32,
                         SWITCH, When::Start(BUILT_AT_START)),
                Setting { key: "later", page: Page::Picture, label: "Later", about: "A",
                          target: field(0x14, Kind::Bool), choices: SWITCH,
                          when: When::Start(AFTER_SETTINGS), env: None },
            ];
            const AFTER_SETTINGS: &str = "declared after the array";
            "#;
        let parsed = parse_settings(text).expect("the &str-const shape must parse");
        let expected = WhenRecord::Start("the title makes its queues once, at start".to_string());
        assert_eq!(parsed.settings.len(), 3);
        assert_eq!(parsed.settings[0].when, expected, "Setting literal");
        assert_eq!(parsed.settings[1].when, expected, "untested(...) helper");
        assert_eq!(
            parsed.settings[2].when,
            WhenRecord::Start("declared after the array".to_string()),
            "a const declared after the array still resolves"
        );
    }

    /// A `When::Start` naming a const the file never declares is a parse
    /// error — the strict parser does not guess at const values.
    #[test]
    fn when_start_with_an_undeclared_const_is_an_error() {
        let text = r#"
            const SWITCH: &[Choice] = &[c("off", 0.0)];
            pub const SETTINGS: &[Setting] = &[
                Setting { key: "x", page: Page::Picture, label: "L", about: "A",
                          target: field(0x10, Kind::Bool), choices: SWITCH,
                          when: When::Start(NEVER_DECLARED), env: None },
            ];
        "#;
        let err = parse_settings(text).unwrap_err();
        assert!(
            format!("{err:#}").contains("NEVER_DECLARED"),
            "the error must name the unknown const, got: {err:#}"
        );
    }

    #[test]
    fn a_web_page_is_not_a_settings_list() {
        assert!(looks_like_a_web_page("\n<!DOCTYPE html><html>"));
        assert!(!looks_like_a_web_page("//! The title's graphics settings"));
    }

    #[test]
    fn parser_matches_the_vendored_vodka_registry() {
        let parsed = vendored_registry(LayerId::VODKA).expect("the vendored vodka file must parse");
        // All but the controller's page: see `controller_options_are_left_out`.
        let vendored: Vec<_> = vodka::SETTINGS
            .iter()
            .filter(|v| v.page != vodka::Page::Controller)
            .collect();
        assert_eq!(parsed.settings.len(), vendored.len(), "setting count");
        assert!(parsed.renamed_keys.is_empty(), "vodka has no renamed keys");
        for (v, p) in vendored.iter().zip(&parsed.settings) {
            assert_eq!(v.key, p.key, "key");
            assert_eq!(v.label, p.label, "label of {}", v.key);
            assert_eq!(v.about, p.about, "about of {}", v.key);
            assert_eq!(page_name(&v.page), p.page, "page of {}", v.key);
            assert_eq!(variant_name(&v.target), p.target, "target of {}", v.key);
            assert_eq!(v.at_launch(), p.at_launch, "at_launch of {}", v.key);
            assert_eq!(
                v.target == vodka::Target::UpscalerScale,
                p.upscaler_scale,
                "upscaler_scale of {}",
                v.key
            );
            assert_eq!(
                v.choices.len(),
                p.choices.len(),
                "choice count of {}",
                v.key
            );
            for (vc, pc) in v.choices.iter().zip(&p.choices) {
                assert_eq!(vc.text, pc.text, "choice text of {}", v.key);
                assert_eq!(
                    vc.value.to_bits(),
                    pc.value.to_bits(),
                    "choice value of {}",
                    v.key
                );
            }
            let expected_when = match v.when {
                vodka::When::Now => WhenRecord::Now,
                vodka::When::Reset => WhenRecord::Reset,
                vodka::When::Start(reason) => WhenRecord::Start(reason.to_string()),
            };
            assert_eq!(expected_when, p.when, "when of {}", v.key);
            assert_eq!(v.env, p.env.as_deref(), "env of {}", v.key);
        }
    }

    #[test]
    fn parser_matches_the_vendored_larp_registry() {
        let parsed =
            vendored_registry(LayerId::LARP_CITY).expect("the vendored larp file must parse");
        let vendored = larp::SETTINGS;
        assert_eq!(parsed.settings.len(), vendored.len(), "setting count");
        for (v, p) in vendored.iter().zip(&parsed.settings) {
            assert_eq!(v.key, p.key, "key");
            assert_eq!(v.label, p.label, "label of {}", v.key);
            assert_eq!(v.about, p.about, "about of {}", v.key);
            assert_eq!(page_name(&v.page), p.page, "page of {}", v.key);
            assert_eq!(variant_name(&v.target), p.target, "target of {}", v.key);
            assert_eq!(
                matches!(v.target, larp::Target::OutputSize { .. }),
                p.at_launch,
                "at_launch of {}",
                v.key
            );
            assert_eq!(
                v.target == larp::Target::UpscalerScale,
                p.upscaler_scale,
                "upscaler_scale of {}",
                v.key
            );
            assert_eq!(
                v.choices.len(),
                p.choices.len(),
                "choice count of {}",
                v.key
            );
            for (vc, pc) in v.choices.iter().zip(&p.choices) {
                assert_eq!(vc.text, pc.text, "choice text of {}", v.key);
                assert_eq!(
                    vc.value.to_bits(),
                    pc.value.to_bits(),
                    "choice value of {}",
                    v.key
                );
            }
            let expected_when = match v.when {
                larp::When::Now => WhenRecord::Now,
                larp::When::Reset => WhenRecord::Reset,
                larp::When::Start(reason) => WhenRecord::Start(reason.to_string()),
            };
            assert_eq!(expected_when, p.when, "when of {}", v.key);
            assert_eq!(v.env, p.env.as_deref(), "env of {}", v.key);
        }
        // RENAMED_KEYS: same pairs, same order.
        assert_eq!(
            parsed.renamed_keys.len(),
            larp::RENAMED_KEYS.len(),
            "renamed key count"
        );
        for ((v_old, v_new), (p_old, p_new)) in larp::RENAMED_KEYS.iter().zip(&parsed.renamed_keys)
        {
            assert_eq!(*v_old, *p_old, "renamed old key");
            assert_eq!(*v_new, *p_new, "renamed new key");
        }
    }

    #[test]
    fn parser_matches_the_vendored_lmb_registry() {
        let parsed =
            vendored_registry(LayerId::LARP_MORE_BETTER).expect("the vendored lmb file must parse");
        let vendored = lmb::SETTINGS;
        assert_eq!(parsed.settings.len(), vendored.len(), "setting count");
        assert!(parsed.renamed_keys.is_empty(), "lmb has no renamed keys");
        for (v, p) in vendored.iter().zip(&parsed.settings) {
            assert_eq!(v.key, p.key, "key");
            assert_eq!(v.label, p.label, "label of {}", v.key);
            assert_eq!(v.about, p.about, "about of {}", v.key);
            assert_eq!(page_name(&v.page), p.page, "page of {}", v.key);
            assert_eq!(variant_name(&v.target), p.target, "target of {}", v.key);
            assert_eq!(
                matches!(v.target, lmb::Target::OutputSize { .. }),
                p.at_launch,
                "at_launch of {}",
                v.key
            );
            assert_eq!(
                v.target == lmb::Target::UpscalerScale,
                p.upscaler_scale,
                "upscaler_scale of {}",
                v.key
            );
            assert_eq!(
                v.choices.len(),
                p.choices.len(),
                "choice count of {}",
                v.key
            );
            for (vc, pc) in v.choices.iter().zip(&p.choices) {
                assert_eq!(vc.text, pc.text, "choice text of {}", v.key);
                assert_eq!(
                    vc.value.to_bits(),
                    pc.value.to_bits(),
                    "choice value of {}",
                    v.key
                );
            }
            let expected_when = match v.when {
                lmb::When::Now => WhenRecord::Now,
                lmb::When::Reset => WhenRecord::Reset,
                lmb::When::Start(reason) => WhenRecord::Start(reason.to_string()),
            };
            assert_eq!(expected_when, p.when, "when of {}", v.key);
            assert_eq!(v.env, p.env.as_deref(), "env of {}", v.key);
        }
    }

    // -- Parser spot checks -------------------------------------------------

    #[test]
    fn numbers_macro_expands_to_stringified_integers() {
        // VODKA's first_person_fov uses an inline `numbers![70, …, 120]`;
        // the text is stringify!'d ("70", never "70.0") and the value is
        // the integer as f64.
        let parsed = vendored_registry(LayerId::VODKA).unwrap();
        let fov = parsed
            .settings
            .iter()
            .find(|s| s.key == "first_person_fov")
            .expect("first_person_fov must exist");
        assert_eq!(fov.choices.len(), 51, "70 through 120 inclusive");
        assert_eq!(fov.choices.first().unwrap().text, "70");
        assert_eq!(fov.choices.first().unwrap().value, 70.0);
        assert_eq!(fov.choices.last().unwrap().text, "120");
        assert_eq!(fov.choices.last().unwrap().value, 120.0);
    }

    /// The overlay key table (`PANEL_KEYS`) writes its virtual-key codes as
    /// `0x70 as f64` casts, and `menu_key` mixes indexed references into the
    /// table (`PANEL_KEYS[0]`, …) with an inline `c(...)`. The parser must
    /// consume the cast (its type is inert — only the number matters) and
    /// resolve the indexed refs to the const's elements, matching the
    /// vendored values bit-for-bit.
    #[test]
    fn overlay_key_table_casts_and_indexed_refs_parse() {
        let parsed = vendored_registry(LayerId::VODKA).unwrap();
        // `panel_key` uses the whole table: `c("f1", 0x70 as f64)` → 112.0.
        let panel_key = parsed
            .settings
            .iter()
            .find(|s| s.key == "panel_key")
            .expect("panel_key must exist");
        assert_eq!(panel_key.choices.first().unwrap().text, "f1");
        assert_eq!(
            panel_key.choices.first().unwrap().value.to_bits(),
            (112.0f64).to_bits(),
            "0x70 as f64 must read as 112.0"
        );
        // `menu_key` = PANEL_KEYS[0..4] + c("f10", 121.0): the indexed refs
        // resolve to the table's first four entries, then the inline choice.
        let menu_key = parsed
            .settings
            .iter()
            .find(|s| s.key == "menu_key")
            .expect("menu_key must exist");
        assert_eq!(menu_key.choices.len(), 5);
        assert_eq!(menu_key.choices[0].text, "f1");
        assert_eq!(menu_key.choices[3].text, "f4");
        assert_eq!(menu_key.choices[4].text, "f10");
        assert_eq!(menu_key.choices[4].value.to_bits(), (121.0f64).to_bits());
    }

    #[test]
    fn parser_is_strict_about_off_shape_input() {
        // No SETTINGS array at all.
        assert!(parse_settings("fn main() {}").is_err());
        // A Setting literal missing a required field.
        let missing_field = "pub const SETTINGS: &[Setting] = &[Setting {\
            key: \"k\", page: Page::Picture, label: \"l\", about: \"a\",\
            target: Target::Field { at: 0x1, kind: Kind::U32 },\
            choices: &[c(\"off\", 0.0)], when: When::Now\
        }];";
        assert!(
            parse_settings(missing_field).is_err(),
            "missing env must fail"
        );
        // An unknown field in a Setting literal.
        let unknown_field = "pub const SETTINGS: &[Setting] = &[Setting {\
            key: \"k\", page: Page::Picture, label: \"l\", about: \"a\",\
            bogus: 1,\
            target: Target::Field { at: 0x1, kind: Kind::U32 },\
            choices: &[c(\"off\", 0.0)], when: When::Now, env: None\
        }];";
        assert!(
            parse_settings(unknown_field).is_err(),
            "unknown field must fail"
        );
        // An unknown choice const reference.
        let unknown_const = "pub const SETTINGS: &[Setting] = &[Setting {\
            key: \"k\", page: Page::Picture, label: \"l\", about: \"a\",\
            target: Target::Field { at: 0x1, kind: Kind::U32 },\
            choices: NOPE, when: When::Now, env: None\
        }];";
        assert!(
            parse_settings(unknown_const).is_err(),
            "unknown const must fail"
        );
    }

    /// The overlay-key syntax the parser now accepts must still fail safe on
    /// off-shape input: an `as` cast onto a non-type, an indexed const ref
    /// past the end of the table, and a fractional index. The "check for
    /// updates" feature parses arbitrary upstream files, so a misread here
    /// must bail rather than silently produce a wrong choice.
    #[test]
    fn parser_is_strict_about_the_new_choice_syntax() {
        // `as` onto a non-type (a number) must fail.
        let bad_cast = "pub const SETTINGS: &[Setting] = &[Setting {\
            key: \"k\", page: Page::Picture, label: \"l\", about: \"a\",\
            target: Target::Field { at: 0x1, kind: Kind::U32 },\
            choices: &[c(\"x\", 0x70 as 3)], when: When::Now, env: None\
        }];";
        assert!(
            parse_settings(bad_cast).is_err(),
            "off-shape cast type must fail"
        );
        // An indexed ref past the end of the table must fail.
        let out_of_range = "const KEYS: &[Choice] = &[c(\"f1\", 0x70 as f64)];\
            pub const SETTINGS: &[Setting] = &[Setting {\
            key: \"k\", page: Page::Picture, label: \"l\", about: \"a\",\
            target: Target::Field { at: 0x1, kind: Kind::U32 },\
            choices: &[KEYS[5]], when: When::Now, env: None\
        }];";
        assert!(
            parse_settings(out_of_range).is_err(),
            "out-of-range index must fail"
        );
        // A fractional index must fail.
        let fractional = "const KEYS: &[Choice] = &[c(\"f1\", 0x70 as f64)];\
            pub const SETTINGS: &[Setting] = &[Setting {\
            key: \"k\", page: Page::Picture, label: \"l\", about: \"a\",\
            target: Target::Field { at: 0x1, kind: Kind::U32 },\
            choices: &[KEYS[1.5]], when: When::Now, env: None\
        }];";
        assert!(
            parse_settings(fractional).is_err(),
            "fractional index must fail"
        );
    }

    // -- Persistence ---------------------------------------------------------

    #[test]
    fn override_store_round_trips_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        set_test_override_path(dir.path().join(OVERRIDE_FILE));

        // Missing file: empty store.
        assert!(load_overrides().unwrap().is_empty());

        let mut store = OverrideStore::new();
        store.insert(
            "vodka".to_string(),
            Arc::new(RunnerOverride {
                source_url: "https://example.invalid/x.rs".to_string(),
                fetched_at: "2026-12-19T00:00:00+00:00".to_string(),
                settings: vec![SettingRecord {
                    key: "k".to_string(),
                    label: "l".to_string(),
                    about: "a".to_string(),
                    page: "picture".to_string(),
                    target: "Field".to_string(),
                    at_launch: false,
                    upscaler_scale: false,
                    choices: vec![ChoiceRecord {
                        text: "off".to_string(),
                        value: 0.0,
                    }],
                    when: WhenRecord::Now,
                    env: None,
                }],
                renamed_keys: vec![],
            }),
        );
        save_overrides(&store).unwrap();
        let loaded = load_overrides().unwrap();
        assert_eq!(loaded, store);
    }

    // -- Diff engine ---------------------------------------------------------

    fn record(key: &str, label: &str) -> SettingRecord {
        SettingRecord {
            key: key.to_string(),
            label: label.to_string(),
            about: "a".to_string(),
            page: "picture".to_string(),
            target: "Field".to_string(),
            at_launch: false,
            upscaler_scale: false,
            choices: vec![ChoiceRecord {
                text: "off".to_string(),
                value: 0.0,
            }],
            when: WhenRecord::Now,
            env: None,
        }
    }

    #[test]
    fn diff_reports_added_removed_and_changed() {
        let vendored = ParsedRegistry {
            settings: vec![
                record("same", "same"),
                record("gone", "gone"),
                record("changed", "old"),
            ],
            renamed_keys: vec![("old_key".to_string(), "mid_key".to_string())],
        };
        let upstream = ParsedRegistry {
            settings: vec![
                record("same", "same"),
                record("changed", "new"),
                record("added", "new"),
            ],
            renamed_keys: vec![("old_key".to_string(), "new_key".to_string())],
        };
        let diff = diff_registries(&vendored, &upstream);
        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.added[0].key, "added");
        assert_eq!(diff.removed.len(), 1);
        assert_eq!(diff.removed[0].key, "gone");
        assert_eq!(diff.changed.len(), 1);
        assert_eq!(diff.changed[0].key, "changed");
        assert_eq!(diff.changed[0].fields, vec!["label".to_string()]);
        assert_eq!(
            diff.renamed_added,
            vec![("old_key".to_string(), "new_key".to_string())]
        );
        assert!(diff.renamed_removed.is_empty());
        assert!(!diff.is_empty());
    }

    #[test]
    fn diff_of_identical_registries_is_empty() {
        let parsed = vendored_registry(LayerId::VODKA).unwrap();
        let diff = diff_registries(&parsed, &parsed);
        assert!(diff.is_empty());
    }

    /// A runtime layer with no vendored `settings_source` gets an empty diff
    /// baseline, so a first upstream check reads every setting as added
    /// instead of failing on the missing baseline.
    #[test]
    fn baseline_registry_is_empty_for_a_runtime_layer_without_a_source() {
        crate::runtime_registry::inject_standard_test_layers();
        let runtime: LayerId = serde_json::from_str(r#""runtime_generic""#).unwrap();
        let baseline = baseline_registry(runtime).unwrap();
        assert!(baseline.settings.is_empty());
        assert!(baseline.renamed_keys.is_empty());

        let upstream = ParsedRegistry {
            settings: vec![record("first", "First setting")],
            renamed_keys: Vec::new(),
        };
        let diff = diff_registries(&baseline, &upstream);
        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.added[0].key, "first");
        assert!(diff.removed.is_empty());
        assert!(diff.changed.is_empty());
    }

    /// A built-in with no active override uses its parsed vendored registry as
    /// the baseline — the override-aware arm only kicks in when an override
    /// exists. Driven through [`baseline_from_override`] with `None` so the
    /// process-global override store stays untouched (parallel-test safe).
    #[test]
    fn baseline_registry_is_the_vendored_registry_for_a_builtin() {
        let baseline = baseline_from_override(LayerId::VODKA, None).unwrap();
        let vendored = vendored_registry(LayerId::VODKA).unwrap();
        assert_eq!(baseline, vendored);
        assert!(!baseline.settings.is_empty());
    }

    /// An active override IS the baseline: the diff is measured against what
    /// the user is already on, so after an apply the freshness badge goes quiet
    /// instead of re-reporting the same drift, and auto-apply doesn't re-apply.
    #[test]
    fn baseline_registry_is_the_active_override_when_one_is_set() {
        let ovr = RunnerOverride {
            source_url: "https://example.invalid/settings.rs".to_string(),
            fetched_at: "2026-12-21T00:00:00+00:00".to_string(),
            settings: vec![record("only", "Only setting")],
            renamed_keys: Vec::new(),
        };
        let baseline = baseline_from_override(LayerId::VODKA, Some(Arc::new(ovr))).unwrap();
        assert_eq!(baseline.settings.len(), 1);
        assert_eq!(baseline.settings[0].key, "only");
        // The vendored registry is NOT the baseline once an override is active.
        let vendored = vendored_registry(LayerId::VODKA).unwrap();
        assert_ne!(baseline, vendored);
    }
}
