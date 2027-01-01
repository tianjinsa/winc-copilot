use serde_json::{Value, json};
use std::path::Path;
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub inline: bool,
    pub nes: bool,
    pub debounce: u64,
    pub respect_gitignore: bool,
    language_allow: Vec<String>,
    language_deny: Vec<String>,
    extension_allow: Vec<String>,
    extension_deny: Vec<String>,
    pub server: String,
    pub node: String,
    pub tab_size: u64,
    spaces: bool,
}

fn tokens(s: &str, extension: bool) -> Vec<String> {
    s.split(|c: char| c.is_whitespace() || ",;，；".contains(c))
        .map(|s| {
            if extension {
                s.trim_start_matches('.')
            } else {
                s
            }
        })
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect()
}

impl Config {
    // Take defaults directly from the same manifest that Winc shows.
    pub fn read(settings: &Value) -> Self {
        let manifest: Value =
            serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/settings.json"))).unwrap();
        let defs = manifest["contributes"]["settings"].as_array().unwrap();
        let value = |name: &str| {
            settings
                .get(name)
                .unwrap_or_else(|| &defs.iter().find(|d| d["key"] == name).unwrap()["default"])
        };
        let s = |name| value(name).as_str().unwrap_or_default().trim();
        Self {
            inline: value("inline").as_bool().unwrap_or(false),
            nes: value("nes").as_bool().unwrap_or(false),
            debounce: value("debounceMs").as_u64().unwrap_or(300).clamp(100, 2000),
            respect_gitignore: value("respectGitignore").as_bool().unwrap_or(true),
            language_allow: tokens(s("languageAllow"), false),
            language_deny: tokens(s("languageDeny"), false),
            extension_allow: tokens(s("extensionAllow"), true),
            extension_deny: tokens(s("extensionDeny"), true),
            server: s("serverPath").into(),
            node: s("nodePath").into(),
            tab_size: value("tabSize").as_u64().unwrap_or(4).clamp(1, 16),
            spaces: value("insertSpaces").as_bool().unwrap_or(true),
        }
    }

    pub fn enabled(&self) -> bool {
        self.inline || self.nes
    }

    pub fn matches(&self, language: &str, path: &str) -> bool {
        let lang = language.to_lowercase();
        let name = path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_lowercase();
        let ext_match = |s: &String| {
            name.strip_suffix(s.as_str())
                .is_some_and(|stem| stem.ends_with('.'))
        };
        !crate::privacy::sensitive_name(path)
            && !self.language_deny.contains(&lang)
            && !self.extension_deny.iter().any(ext_match)
            && (self.language_allow.is_empty() || self.language_allow.contains(&lang))
            && (self.extension_allow.is_empty() || self.extension_allow.iter().any(ext_match))
    }

    pub fn formatting(&self) -> Value {
        json!({"insertSpaces":self.spaces, "tabSize":self.tab_size})
    }
}

pub fn language_id<'a>(id: &'a str, path: &str) -> &'a str {
    match id {
        "tsx" => "typescriptreact",
        "jsx" => "javascriptreact",
        "javascript" if path.to_ascii_lowercase().ends_with(".jsx") => "javascriptreact",
        "shell" => "shellscript",
        "batch" => "bat",
        "objective-c" => "objective-c",
        "objective-cpp" => "objective-cpp",
        _ => id,
    }
}

pub fn file_uri(path: &str) -> Option<String> {
    #[cfg(windows)]
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    if path.starts_with(r"\\") || path.starts_with("//") || path.contains('\0') {
        return None;
    }
    let local = Path::new(path);
    if !local.is_absolute() {
        return None;
    }
    Url::from_file_path(local).ok().map(Into::into)
}

pub fn folders(root: &Value, extra: &Value) -> Vec<Value> {
    let mut result = Vec::new();
    for f in std::iter::once(root).chain(extra.as_array().into_iter().flatten()) {
        if !f["remote"].is_null() {
            continue;
        }
        let Some(path) = f["path"].as_str() else {
            continue;
        };
        let Some(uri) = file_uri(path) else {
            continue;
        };
        if result.iter().any(|x: &Value| x["uri"] == uri) {
            continue;
        }
        let name = Path::new(path)
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or(path);
        result.push(json!({"uri":uri, "name":name}));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_uri_only() {
        for invalid in ["relative/a.rs", "//host/share", r"\\host\share", "a\0b"] {
            assert!(file_uri(invalid).is_none());
        }
        #[cfg(windows)]
        assert_eq!(
            file_uri(r"\\?\C:\a #%.rs").as_deref(),
            Some("file:///C:/a%20%23%25.rs")
        );
        #[cfg(windows)]
        assert_eq!(file_uri(r"c:\a.rs").as_deref(), Some("file:///C:/a.rs"));
        #[cfg(unix)]
        {
            assert_eq!(
                file_uri("/a #%.rs").as_deref(),
                Some("file:///a%20%23%25.rs")
            );
            assert!(file_uri(r"C:\a.rs").is_none());
        }
    }

    #[test]
    fn both_lists_and_both_denials() {
        let c = Config::read(&json!({
            "languageAllow":"TypeScript，tsx, rust", "languageDeny":"RUST",
            "extensionAllow":" .TS tsx RS ", "extensionDeny":".D.Ts"
        }));
        assert!(c.matches("typescript", r"D:\foo.bar\A.TS"));
        assert!(!c.matches("typescript", "A.D.ts"));
        assert!(!c.matches("typescript", "file.mts"));
        assert!(!c.matches("rust", "file.rs"));
        assert!(!c.matches("javascript", "file.ts"));
        assert!(!c.matches("tsx", "tsx"));
        assert!(c.matches("tsx", "f.tsx"));
    }

    #[test]
    fn defaults_and_empty_whitelists() {
        let c = Config::read(&Value::Null);
        assert!(c.matches("rust", "lib.rs"));
        assert!(c.matches("shell", "script.sh"));
        assert!(!c.matches("shell", ".envrc"));
        assert!(!c.matches("shell", "/project/.ENVRC"));
        assert!(!c.matches("shell", r"C:\project\.envrc"));
        assert!(!c.matches("shell", "local.envrc"));
        assert!(c.matches("shell", "myenvrc"));
        assert!(!c.matches("markdown", "log.md"));
        assert!(!c.matches("javascript", "x.MIN.JS"));
        let c = Config::read(&json!({"languageAllow":"", "extensionAllow":""}));
        assert!(c.matches("custom", "no-extension"));
        let permissive = Config::read(&json!({"languageAllow":"", "extensionDeny":"",
            "languageDeny":"", "respectGitignore":false}));
        for name in [
            ".env.production",
            ".envrc",
            "id_rsa",
            ".npmrc",
            "secret.key",
        ] {
            assert!(!permissive.matches("shell", name));
        }
        assert!(!permissive.respect_gitignore);
        assert!(!c.matches("custom", ".env"));
        assert!(!c.matches("dotenv", "secrets.txt"));
        assert_eq!(language_id("tsx", "x.tsx"), "typescriptreact");
        assert_eq!(language_id("javascript", "x.JSX"), "javascriptreact");
    }
}
