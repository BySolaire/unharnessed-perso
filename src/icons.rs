//! Shared icon vocabulary. Never use an ACP string as an asset path or URL.
use super::*;
use serde_json::Value;
mod catalog;
pub fn load(s: &str) -> Option<&'static [u8]> {
    catalog::load(s)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark(pub &'static str, pub u32);
// Do not let GPUI guess whether a single-word resource name is a URI.
fn color_icon(asset: &'static str, mono: &'static str, sz: f32, tint: u32) -> Img {
    img(ImageSource::Resource(Resource::Embedded(asset.into())))
        .size(px(sz))
        .with_loading(move || ui::glyph(mono, sz, tint).into_any_element())
        .with_fallback(move || ui::glyph(mono, sz, tint).into_any_element())
}
impl Mark {
    pub fn small(self, sz: f32) -> Div {
        let mut d = row().size(px(sz)).justify_center().flex_shrink_0();
        if catalog::PICTURES.contains(&self.0) {
            return d.child(color_icon(self.0, "mcp", sz, self.1));
        }
        // Our logo fills its box; brand icons keep a margin.
        let sz = if self.0 == "glyph" { sz * 0.78 } else { sz };
        if let Some(asset) = catalog::vivid(self.0) {
            d = d.child(color_icon(asset, self.0, sz, self.1))
        } else {
            d = d.child(ui::glyph(self.0, sz, self.1))
        }
        d
    }
    pub fn badge(self, sz: f32) -> Div {
        if catalog::PICTURES.contains(&self.0) {
            return self.small(sz);
        }
        let (bg, fg, asset) = catalog::palette(self.0);
        let side = (sz
            * if matches!(self.0, "vercel" | "xai" | "zai" | "kimi") {
                0.59
            } else {
                0.68
            })
        .round();
        let d = row()
            .size(px(sz))
            .flex_shrink_0()
            .rounded_full()
            .justify_center()
            .bg(rgb(bg));
        if let Some(asset) = asset {
            d.child(color_icon(asset, self.0, side, fg))
        } else {
            d.child(ui::glyph(self.0, side, fg))
        }
    }
}
pub fn brand(k: &'static str) -> Mark {
    let ink = match k {
        "claude" => crate::look::CLAUDE,
        "openai" | "xai" | "grok" | "anthropic" | "github" | "githubcopilot" | "ollama" => 0xe3e3e5,
        "mistral" => 0xff9958,
        "deepseek" => 0x5f7aff,
        "meta" | "gemma" => 0x799dff,
        // Its blue, lighter: the exact one is hard to read on a dark background.
        "qwen" => 0x5b74ff,
        "groq" => 0xff5a26,
        "cloudflare" | "workersai" => 0xf6821f,
        "cerebras" => 0xf15a29,
        "openrouter" => 0xc8ff66,
        "huggingface" => 0xffd871,
        "nvidia" => 0x9bd942,
        "minimax" => 0xff769e,
        _ => 0xccd3db,
    };
    Mark(k, ink)
}
/// A brand saved by this app. Any other text gets the neutral icon.
pub fn known(brand_id: &str) -> Mark {
    let key = [
        "claude", "openai", "gemini", "grok", "deepseek", "mistral", "qwen", "kimi", "meta",
    ]
    .into_iter()
    .find(|k| *k == brand_id);
    key.map_or(Mark("glyph", look::ICE), brand)
}
pub fn provider(id: &str, local: bool) -> Mark {
    brand(
        catalog::provider(&id.to_ascii_lowercase()).unwrap_or(if local {
            "monitor"
        } else {
            "chip"
        }),
    )
}
pub fn service(id: &str) -> Mark {
    let key = id.to_ascii_lowercase();
    let key = key.strip_prefix("mcp:").unwrap_or(&key);
    let key = key
        .strip_prefix("@modelcontextprotocol/server-")
        .or_else(|| key.strip_prefix("mcp-server-"))
        .unwrap_or(key);
    brand(catalog::service(key).unwrap_or("mcp"))
}
/// Sites whose logo is in the app. Exact domains only: a look-alike address must
/// not borrow the logo of another site.
pub fn site(host: &str) -> Option<Mark> {
    let host = host.strip_prefix("www.").unwrap_or(host);
    let key = match host {
        "github.com" | "gist.github.com" | "docs.github.com" | "raw.githubusercontent.com" => {
            "github"
        }
        "gitlab.com" => "gitlab",
        "openai.com" | "platform.openai.com" | "chatgpt.com" => "openai",
        "claude.ai" | "claude.com" | "code.claude.com" => "claude",
        "anthropic.com" | "docs.anthropic.com" | "console.anthropic.com" => "anthropic",
        "vercel.com" => "vercel",
        "notion.so" | "notion.com" => "notion",
        "linear.app" => "linear",
        "figma.com" => "figma",
        "ollama.com" => "ollama",
        "openrouter.ai" => "openrouter",
        "x.ai" => "xai",
        "resend.com" => "resend",
        "railway.com" => "railway",
        "expo.dev" => "expo",
        "stripe.com" | "docs.stripe.com" => "stripe",
        "supabase.com" => "supabase",
        "discord.com" | "discord.gg" => "discord",
        _ => return None,
    };
    let (back, _, _) = catalog::palette(key);
    let light = [16, 8, 0].map(|s| back >> s & 255).into_iter().max()?;
    Some(Mark(key, if light > 150 { back } else { 0xe9e9eb }))
}
pub fn family(raw: &str) -> Option<&'static str> {
    let lower = raw.to_ascii_lowercase();
    let id = lower.rsplit('/').next()?.trim();
    for token in id.split(|c: char| !c.is_ascii_alphanumeric()) {
        let k = match token {
            "claude" | "opus" | "haiku" | "sonnet" => "claude",
            "gpt" | "chatgpt" | "codex" | "o1" | "o3" | "o4" | "dall" => "openai",
            "gemini" => "gemini",
            "gemma" => "gemma",
            "grok" => "grok",
            "deepseek" => "deepseek",
            "llama" => "meta",
            "mistral" | "codestral" | "magistral" | "ministral" | "devstral" | "pixtral" => {
                "mistral"
            }
            "qwen" | "qwen2" | "qwen3" | "qwen3coder" => "qwen",
            "kimi" => "kimi",
            "glm" => "zai",
            "minimax" => "minimax",
            "mimo" => "xiaomimimo",
            "command" => "cohere",
            "nova" => "bedrock",
            "nemotron" => "nvidia",
            "sonar" => "perplexity",
            "phi" => "microsoft",
            _ => continue,
        };
        return Some(k);
    }
    None
}
/// Prefer the model family over its gateway. Older agents only provide a label or JSON pair.
pub fn model(v: &Value) -> Mark {
    let meta = &v["_meta"]["unharnessed"]["model"];
    let display = v["name"].as_str().unwrap_or_default();
    let (label, hint) = display
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once(" ("))
        .unwrap_or((display, ""));
    let raw = v["value"].as_str().or(v.as_str()).unwrap_or_default();
    let mut mark = meta["name"]
        .as_str()
        .and_then(family)
        .or_else(|| family(label))
        .or_else(|| meta["id"].as_str().and_then(family));
    let mut host = meta["provider"]
        .as_str()
        .and_then(catalog::provider)
        .or_else(|| catalog::provider(hint));
    if mark.is_none() {
        if raw.starts_with('[') {
            if let Ok([provider, id]) = serde_json::from_str::<[String; 2]>(raw) {
                mark = family(&id);
                host = host.or_else(|| catalog::provider(&provider))
            }
        } else {
            mark = family(raw)
        }
    }
    brand(mark.or(host).unwrap_or("model7"))
}
pub fn effort(v: &str) -> Mark {
    Mark(
        match v {
            "off" => "block",
            "minimal" | "low" => "effort-low",
            "medium" => "effort-mid",
            "high" => "effort-high",
            "max" | "xhigh" => "bolt",
            _ => "effort",
        },
        0xc5c8cf,
    )
}
pub fn skill(v: &str) -> Mark {
    let key = v.trim_start_matches('/').to_ascii_lowercase();
    match key.as_str() {
        "mcp" => Mark("mcp", 0xb4bdff),
        "goal" => Mark("goal", 0xe7b681),
        "attach-image" | "image" => Mark("image", 0x8dd3b7),
        "review" | "review-code" | "revue-code" => Mark("diff", ICE),
        "git" | "commit" => Mark("git", 0xf48e6f),
        "help" | "docs" => Mark("book", ICE),
        "compact" => Mark("layers", ICE),
        "model" => Mark("model7", ICE),
        "clear" | "reset" => Mark("refresh6", DIM),
        _ if v.starts_with('/') => Mark("slash", 0xabe3fa),
        _ => Mark("skill7", 0xc9aeff),
    }
}
pub fn file(name: &str) -> Mark {
    let base = name
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let by =
        |f: fn(&str) -> Option<usize>| base.match_indices('.').find_map(|(i, _)| f(&base[i + 1..]));
    let ix = catalog::names(&base)
        .or_else(|| by(catalog::exts))
        .or_else(|| catalog::langnames(&base))
        .or_else(|| by(catalog::langexts))
        .unwrap_or(catalog::DEFAULT);
    let (key, tint) = catalog::FILES[ix];
    Mark(key, if tint == 0x6d8086 { 0xa4b6bd } else { tint })
}
pub fn path(path: &std::path::Path, sz: f32) -> Div {
    file(&path.file_name().unwrap_or_default().to_string_lossy()).small(sz)
}
pub fn language(lang: &str) -> Mark {
    let lower = lang.to_ascii_lowercase();
    let ext = match lower.as_str() {
        "" => return Mark("code6", DIM),
        "rust" => "rs",
        "python" | "python3" => "py",
        "javascript" => "js",
        "typescript" => "ts",
        "ruby" => "rb",
        "markdown" => "md",
        "shell" | "bash" | "zsh" => "sh",
        "c++" => "cpp",
        "csharp" => "cs",
        s => s,
    };
    file(&format!("code.{ext}"))
}

#[cfg(test)]
mod tests {
    use super::{catalog, file, language, load, model, provider, service, skill};
    use serde_json::json;
    #[test]
    fn family_over_gateway() {
        let m = json!({"name":"Claude Opus 4.6 (amazon-bedrock)","_meta":{"unharnessed":{"model":{"provider":"amazon-bedrock"}}}});
        assert_eq!(model(&m).0, "claude");
        assert_eq!(
            model(&json!({"value":"[\"openrouter\",\"openai/gpt-5.4\"]"})).0,
            "openai"
        );
        assert_eq!(
            model(&json!({"name":"Unknown (google-vertex)"})).0,
            "vertexai"
        );
        assert_eq!(model(&json!({"name":"Orion 7B"})).0, "model7");
    }
    #[test]
    fn services_are_not_asset_paths() {
        assert_eq!(provider("openai-codex", false).0, "openai");
        assert_eq!(provider("anthropic", false).0, "claude");
        assert_eq!(provider("xai", false).0, "grok");
        assert_eq!(provider("custom", true).0, "monitor");
        assert_eq!(service("mcp:github").0, "github");
        assert_eq!(service("@modelcontextprotocol/server-Linear").0, "linear");
        assert_eq!(service("https://example.com/github.svg").0, "mcp");
        assert!(load("../../private").is_none());
        assert_eq!(skill("/mcp").0, "mcp");
    }
    #[test]
    fn seti_specificity() {
        assert_eq!(file("src/APP.TEST.TS").0, catalog::FILES[161].0);
        assert_ne!(file("README.md"), file("demo.md"));
        assert_eq!(file("café.RS"), language("rust"));
        assert_eq!(file("test.py"), language("Python"));
        assert_eq!(file("unknown.orion").0, catalog::FILES[catalog::DEFAULT].0);
    }
    #[test]
    fn local_catalog_complete() {
        for &(key, _) in catalog::FILES {
            assert!(load(key).is_some(), "{key}")
        }
        for key in [
            "airtable",
            "anthropic",
            "appwrite",
            "asana",
            "atlassian",
            "aws",
            "azure",
            "bedrock",
            "brave",
            "cerebras",
            "claude",
            "clickhouse",
            "clickup",
            "cloudflare",
            "cloudinary",
            "cohere",
            "confluence",
            "cursor",
            "deepseek",
            "discord",
            "docker",
            "dropbox",
            "elasticsearch",
            "elixir",
            "exa",
            "expo",
            "figma",
            "fireworks",
            "gemini",
            "gemma",
            "git",
            "github",
            "githubcopilot",
            "gitlab",
            "gmail",
            "googlecalendar",
            "googledrive",
            "grafana",
            "greptile",
            "grok",
            "groq",
            "hostinger",
            "huggingface",
            "intercom",
            "jira",
            "kimi",
            "linear",
            "lmstudio",
            "lovable",
            "mapbox",
            "mcp",
            "mercadopago",
            "meta",
            "microsoft",
            "minimax",
            "mistral",
            "mongodb",
            "moonshot",
            "n8n",
            "neon",
            "netlify",
            "newrelic",
            "notion",
            "nvidia",
            "ollama",
            "openai",
            "opencode",
            "openrouter",
            "pagerduty",
            "perplexity",
            "postgresql",
            "posthog",
            "postman",
            "primeintellect",
            "prisma",
            "pydantic",
            "qwen",
            "railway",
            "raycast",
            "redis",
            "resend",
            "revenuecat",
            "sanity",
            "sentry",
            "sonatype",
            "sqlite",
            "stripe",
            "supabase",
            "together",
            "trello",
            "vercel",
            "vertexai",
            "vllm",
            "wix",
            "workersai",
            "xai",
            "xiaomimimo",
            "zai",
            "zapier",
            "zhipu",
            "zoho",
            "zoom",
        ] {
            assert!(load(key).is_some(), "{key}");
            if let Some(extra) = catalog::palette(key).2 {
                assert!(load(extra).is_some(), "{extra}")
            }
            if let Some(extra) = catalog::vivid(key) {
                assert!(load(extra).is_some(), "{extra}")
            }
        }
        for key in catalog::PICTURES {
            assert!(
                load(key).is_some_and(|b| b.starts_with(b"\x89PNG")),
                "{key}"
            );
            assert_eq!(service(key).0, key);
        }
        assert_eq!(service("vanta-eu").0, "vanta");
    }
}
