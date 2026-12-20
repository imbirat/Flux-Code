use super::keys;
use crate::error::AppResult;

#[derive(Debug, Clone, Copy)]
pub struct SearchProviderDef {
    pub id: &'static str,
    pub name: &'static str,
    pub key_url: &'static str,
}

/// Optional web-search providers. Their keys live in Windows Credential
/// Manager under a `search:` namespace so they never collide with model
/// provider entries and are never written to SQLite or the frontend.
pub const PROVIDERS: &[SearchProviderDef] = &[
    SearchProviderDef {
        id: "brave",
        name: "Brave Search",
        key_url: "https://api.search.brave.com/app/keys",
    },
    SearchProviderDef {
        id: "tavily",
        name: "Tavily",
        key_url: "https://app.tavily.com/home",
    },
];

pub fn find(id: &str) -> Option<&'static SearchProviderDef> {
    PROVIDERS.iter().find(|provider| provider.id == id)
}

fn vault_user(id: &str) -> String {
    format!("search:{id}")
}

pub fn stored_key(id: &str) -> Option<String> {
    keys::get_key(&vault_user(id)).ok().flatten()
}

pub fn set_key(id: &str, key: &str) -> AppResult<()> {
    keys::set_key(&vault_user(id), key)
}

pub fn delete_key(id: &str) -> AppResult<()> {
    keys::delete_key(&vault_user(id))
}

fn env_key(id: &str) -> Option<String> {
    let names: &[&str] = match id {
        "brave" => &["FLUX_BRAVE_SEARCH_KEY", "BRAVE_API_KEY"],
        "tavily" => &["TAVILY_API_KEY"],
        _ => &[],
    };
    names.iter().find_map(|name| {
        std::env::var(name)
            .ok()
            .filter(|value| !value.trim().is_empty())
    })
}

/// A key saved in the credential vault wins; environment variables remain a
/// fallback for development and CI setups without a UI-configured key.
pub fn active_key(id: &str) -> Option<String> {
    stored_key(id).or_else(|| env_key(id))
}

pub fn configured() -> bool {
    PROVIDERS.iter().any(|provider| active_key(provider.id).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_known_providers() {
        assert_eq!(find("brave").map(|p| p.name), Some("Brave Search"));
        assert_eq!(find("tavily").map(|p| p.name), Some("Tavily"));
        assert!(find("unknown").is_none());
        assert!(find("search:brave").is_none());
    }

    #[test]
    fn vault_names_are_namespaced() {
        assert_eq!(vault_user("brave"), "search:brave");
        assert_eq!(vault_user("tavily"), "search:tavily");
    }
}
