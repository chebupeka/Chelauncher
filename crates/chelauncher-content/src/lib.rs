pub mod connection;
pub mod curseforge;
pub mod dependency;
pub mod generator;
pub mod install;
pub mod modrinth;
pub mod openrouter;
pub mod planner;
pub mod sources;

pub use connection::CurseForgeConnection;
pub use curseforge::{CurseForgeApiKey, CurseForgeProvider};
pub use dependency::ProviderDependencyResolver;
pub use generator::{GeneratedModpack, ModpackGenerator, ModpackRequest};
pub use install::{
    AssetRequest, BOOST_EXTRAS, BOOST_MODS, BoostMod, BoostOptions, BoostReport,
    CurseForgeInstaller, ExportReport, ModPreview, ModUpdateReport, RenderEngine, RoomMod,
    ServerMod, ServerPlan, UpdateChoice, UpdatePreview, ensure_menu_mod, render_engines,
    room_inventory, room_missing, server_plan, validate_room,
};
pub use modrinth::ModrinthProvider;
pub use openrouter::{AiModel, OpenRouterClient};
pub use sources::{ContentSource, ContentSources};

#[cfg(test)]
mod test_support;
