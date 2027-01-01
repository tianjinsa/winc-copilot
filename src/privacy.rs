//! Local send-side privacy policy. The CLS is a separate process, not a sandbox.
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{ErrorKind, Read},
    path::{Component, Path, PathBuf},
};
use url::Url;

const EXTRA_IGNORE: &str = ".copilot-suggestions-ignore";
const MAX_RULE_BYTES: u64 = 256 * 1024;

pub fn sensitive_name(path: &str) -> bool {
    let parts: Vec<_> = path
        .split(['/', '\\'])
        .map(str::to_ascii_lowercase)
        .collect();
    if parts.iter().any(|p| {
        matches!(
            p.as_str(),
            ".git" | ".ssh" | ".aws" | ".gnupg" | "node_modules" | "target" | ".venv" | "venv"
        )
    }) {
        return true;
    }
    let name = parts.last().map(String::as_str).unwrap_or("");
    if name.is_empty()
        || name.starts_with(".env.")
        || name.ends_with(".env")
        || matches!(
            name,
            ".env"
                | ".envrc"
                | ".npmrc"
                | ".netrc"
                | ".pypirc"
                | "id_rsa"
                | "id_ed25519"
                | "id_ecdsa"
                | "id_dsa"
                | "credentials.json"
                | "service-account.json"
                | ".gitignore"
                | EXTRA_IGNORE
        )
    {
        return true;
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e);
    if ext.is_some_and(|e| {
        matches!(
            e,
            "pem" | "key" | "p8" | "p12" | "pfx" | "jks" | "keystore" | "kdbx" | "crt" | "der"
        )
    }) {
        return true;
    }
    // Do not forbid ordinary source modules merely because they handle credentials.
    let data_or_script = ext.is_none()
        || ext.is_some_and(|e| {
            matches!(
                e,
                "json"
                    | "jsonc"
                    | "yaml"
                    | "yml"
                    | "toml"
                    | "ini"
                    | "cfg"
                    | "conf"
                    | "env"
                    | "txt"
                    | "xml"
                    | "properties"
                    | "plist"
                    | "csv"
                    | "sql"
                    | "bak"
                    | "log"
                    | "sh"
                    | "bash"
                    | "zsh"
                    | "ps1"
                    | "bat"
                    | "cmd"
                    | "tf"
                    | "tfvars"
            )
        });
    data_or_script
        && [
            "secret",
            "credential",
            "private_key",
            "privatekey",
            "passwd",
        ]
        .iter()
        .any(|token| name.contains(token))
}

// Existing aliases are checked by their actual location as well. New files
// may not exist yet: resolve their nearest existing ancestor. Never accept a
// broken link or indeterminate path as a valid new file.
fn resolved(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    if cfg!(windows)
        && path
            .components()
            .skip(1)
            .any(|c| c.as_os_str().to_str().is_none_or(|name| name.contains(':')))
    {
        return None;
    }
    let mut cur = path;
    let mut tail = Vec::new();
    loop {
        match fs::canonicalize(cur) {
            Ok(mut p) => {
                // Windows canonicalize returns extended-length paths. Use the
                // ordinary local spelling consistently for rule matching.
                #[cfg(windows)]
                {
                    let s = p.to_str()?;
                    if let Some(local) = s.strip_prefix(r"\\?\") {
                        if local.starts_with("UNC\\") || local.starts_with("unc\\") {
                            return None;
                        }
                        p = PathBuf::from(local);
                    }
                }
                for name in tail.iter().rev() {
                    p.push(name);
                }
                return Some(p);
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                // A dangling symlink/reparse point is not a missing ordinary file.
                match fs::symlink_metadata(cur) {
                    Err(e) if e.kind() == ErrorKind::NotFound => (),
                    _ => return None,
                }
                tail.push(cur.file_name()?.to_owned());
                cur = cur.parent()?;
            }
            Err(_) => return None,
        }
    }
}

#[derive(Default)]
pub struct Privacy {
    rules: HashMap<PathBuf, (Vec<u8>, Gitignore)>,
    checked: HashSet<PathBuf>,
    invalid: HashSet<PathBuf>,
    roots: Vec<PathBuf>,
}

impl Privacy {
    pub fn begin(&mut self, folders: &[Value]) {
        self.checked.clear();
        self.invalid.clear();
        self.roots = folders
            .iter()
            .filter_map(|f| {
                let uri = Url::parse(f["uri"].as_str()?).ok()?;
                let path = uri.to_file_path().ok()?;
                resolved(&path)
            })
            .collect();
        if self.rules.len() > 128 {
            self.rules.clear();
        }
    }

    fn workspace_root(&self, path: &Path) -> Option<PathBuf> {
        self.roots
            .iter()
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.components().count())
            .cloned()
    }

    fn root(&self, path: &Path) -> Option<PathBuf> {
        let parent = path.parent()?;
        for dir in parent.ancestors() {
            match fs::symlink_metadata(dir.join(".git")) {
                Ok(_) => return Some(dir.to_owned()),
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                Err(_) => return None,
            }
        }
        Some(
            self.workspace_root(path)
                .unwrap_or_else(|| parent.to_owned()),
        )
    }

    fn rule(&mut self, dir: &Path, name: &str) -> Result<Option<&Gitignore>, ()> {
        let path = dir.join(name);
        if self.checked.insert(path.clone()) {
            let result = (|| -> Result<Option<Vec<u8>>, ()> {
                let meta = match fs::symlink_metadata(&path) {
                    Ok(m) => m,
                    Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                    Err(_) => return Err(()),
                };
                if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_RULE_BYTES {
                    return Err(());
                }
                let mut bytes = Vec::new();
                fs::File::open(&path)
                    .map_err(|_| ())?
                    .take(MAX_RULE_BYTES + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| ())?;
                if bytes.len() as u64 > MAX_RULE_BYTES {
                    return Err(());
                }
                Ok(Some(bytes))
            })();
            match result {
                Ok(None) => {
                    self.rules.remove(&path);
                }
                Ok(Some(bytes)) => {
                    if !self.rules.get(&path).is_some_and(|(old, _)| *old == bytes) {
                        let built = (|| -> Result<Gitignore, ()> {
                            let mut builder = GitignoreBuilder::new(dir);
                            builder
                                .case_insensitive(cfg!(windows) || cfg!(target_os = "macos"))
                                .map_err(|_| ())?;
                            let text = std::str::from_utf8(&bytes).map_err(|_| ())?;
                            for line in text.trim_start_matches('\u{feff}').lines() {
                                builder.add_line(Some(path.clone()), line).map_err(|_| ())?;
                            }
                            builder.build().map_err(|_| ())
                        })();
                        match built {
                            Ok(m) => {
                                self.rules.insert(path.clone(), (bytes, m));
                            }
                            Err(_) => {
                                self.invalid.insert(path.clone());
                            }
                        }
                    }
                }
                Err(_) => {
                    self.invalid.insert(path.clone());
                }
            }
        }
        if self.invalid.contains(&path) {
            return Err(());
        }
        Ok(self.rules.get(&path).map(|(_, m)| m))
    }

    // Evaluate every ancestor in order, as Git does: a child cannot be
    // unignored if its parent directory remains excluded. Nested .gitignore
    // files override ancestors only within the directory that owns them.
    fn ignored(&mut self, root: &Path, path: &Path, git: bool) -> Result<bool, ()> {
        let rel = path.strip_prefix(root).map_err(|_| ())?;
        let mut dirs = vec![root.to_owned()];
        let mut candidate = root.to_owned();
        let parts: Vec<_> = rel.components().collect();
        for (i, part) in parts.iter().enumerate() {
            candidate.push(part.as_os_str());
            let is_dir = i + 1 < parts.len();
            if git {
                let mut ignored = false;
                for dir in &dirs {
                    if let Some(matcher) = self.rule(dir, ".gitignore")? {
                        let m = matcher.matched(&candidate, is_dir);
                        if !m.is_none() {
                            ignored = m.is_ignore();
                        }
                    }
                }
                if ignored {
                    return Ok(true);
                }
            }
            if let Some(matcher) = self.rule(root, EXTRA_IGNORE)?
                && matcher.matched(&candidate, is_dir).is_ignore()
            {
                return Ok(true);
            }
            if is_dir {
                dirs.push(candidate.clone());
            }
        }
        Ok(false)
    }

    pub fn blocked(&mut self, path: &str, git: bool) -> bool {
        if sensitive_name(path) {
            return true;
        }
        let p = Path::new(path);
        let Some(real) = resolved(p) else {
            return true;
        };
        if real.to_str().is_none_or(sensitive_name) {
            return true;
        }
        // Check the actual target first. Check the editor spelling too
        // when it differs, so an alias cannot bypass an ignore rule or
        // leave the project that contains the link.
        let Some(root) = self.root(&real) else {
            return true;
        };
        if self.ignored(&root, &real, git).unwrap_or(true) {
            return true;
        }
        if p == real {
            return false;
        }
        let Some(lex_root) = self.root(p) else {
            return true;
        };
        let Some(resolved_root) = resolved(&lex_root) else {
            return true;
        };
        !real.starts_with(resolved_root) || self.ignored(&lex_root, p, git).unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_paths_are_not_source_name_substrings() {
        for p in [
            ".env.production",
            ".NPMRC",
            "id_ed25519",
            "id_rsa",
            "team/private_key.yaml",
            "src/export_secrets.sh",
            "cert.crt",
            r"C:\Users\test\.ssh\config",
            "/work/node_modules/pkg/main.js",
            "/work/.aws/credentials",
            ".copilot-suggestions-ignore",
        ] {
            assert!(sensitive_name(p), "{p}");
        }
        assert!(!sensitive_name("src/secret_manager.rs"));
        assert!(!sensitive_name("src/credentials.ts"));
    }

    #[test]
    fn gitignore_and_project_rules_are_independent_and_live() {
        let root = std::env::temp_dir().join(format!(
            "copilot-privacy-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(
            root.join(".gitignore"),
            "*.rs\n!src/\n!src/main.rs\nbuild/\n!build/keep.rs\n",
        )
        .unwrap();
        fs::write(root.join("src/.gitignore"), "!other.rs\n").unwrap();
        fs::write(root.join(EXTRA_IGNORE), "src/main.rs\n!.env.production\n").unwrap();
        let mut privacy = Privacy::default();
        let check =
            |p: &mut Privacy, name: &str, git| p.blocked(root.join(name).to_str().unwrap(), git);
        privacy.begin(&[]);
        assert!(check(&mut privacy, "src/main.rs", true));
        assert!(!check(&mut privacy, "src/other.rs", true));
        assert!(check(&mut privacy, "build/keep.rs", true));
        assert!(check(&mut privacy, ".env.production", false));
        assert!(!check(&mut privacy, "new.rs", false));
        fs::write(root.join(EXTRA_IGNORE), "src/other.rs\n").unwrap();
        privacy.begin(&[]);
        assert!(!check(&mut privacy, "src/main.rs", true));
        assert!(check(&mut privacy, "src/other.rs", true));
        // Rule content changes, even with unchanged byte length, are re-read.
        assert!(!check(&mut privacy, "new.rs", false));
        fs::write(root.join(EXTRA_IGNORE), [0xff, 0xfe]).unwrap();
        privacy.begin(&[]);
        assert!(check(&mut privacy, "new.rs", false));
        fs::remove_file(root.join(EXTRA_IGNORE)).unwrap();
        privacy.begin(&[]);
        assert!(!check(&mut privacy, "new.rs", false));
        // Existing aliases are checked against the real target. Windows may
        // require Developer Mode; the same assertions run on Unix.
        fs::write(root.join(".env.production"), "synthetic").unwrap();
        let alias = root.join("alias.rs");
        #[cfg(unix)]
        let link = std::os::unix::fs::symlink(root.join(".env.production"), &alias);
        #[cfg(windows)]
        let link = std::os::windows::fs::symlink_file(root.join(".env.production"), &alias);
        #[cfg(any(windows, unix))]
        match link {
            Ok(()) => {
                privacy.begin(&[]);
                assert!(check(&mut privacy, "alias.rs", false));
            }
            Err(e)
                if cfg!(windows)
                    && (e.kind() == ErrorKind::PermissionDenied
                        || e.raw_os_error() == Some(1314)) =>
            {
                eprintln!("symlink test unavailable: {e}")
            }
            Err(e) => panic!("symlink fixture: {e}"),
        }
        fs::remove_dir_all(root).unwrap();
    }
}
