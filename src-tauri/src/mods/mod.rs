//! Modrinth mod browsing (search, facets/tags, install/uninstall, updates,
//! presets, and `.mrpack` modpacks). Modrinth is the only mod provider, and its
//! public endpoints need no API key — requests go anonymously to
//! api.modrinth.com with our identifying User-Agent (see http.rs).

pub mod install;
pub mod modpacks;
pub mod search;
pub mod types;
pub mod updates;

pub use install::{
    install_missing_deps, install_mod, install_project_file, list_installed_mods, uninstall_mod,
};
pub use modpacks::install_modpack;
pub use search::{get_facets, search_mods};
pub use types::{
    DepInfo, MissingDep, ModPreflight, ModResult, PreflightIssue, UpdateInfo, MODRINTH,
};
pub use updates::{
    apply_mod_updates, ensure_essentials_preset, ensure_performance_preset, mod_preflight,
};
pub(crate) use updates::preflight_hard_conflicts;
