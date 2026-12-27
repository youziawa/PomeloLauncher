//! 实例目录内容：模组启停/本地导入/更新、JAR 元数据与前置检测、资源包/光影/截图、存档与服务器列表。

pub mod jar_meta;
pub mod mods;
pub mod nbt;
pub mod packs;
pub mod saves;

#[cfg(test)]
mod tests;

pub use jar_meta::{check_missing_mod_deps, inspect_mod_jar, JarModMeta, MissingModDep};
pub use mods::{
    count_mods, delete_mod, find_local_mod_match, install_dropped_bytes, install_dropped_file,
    install_local_mods, list_mods, murmur2_of_mod, safe_file_name, set_mod_enabled, sha1_of_mod,
    LocalModMatch, ModFile,
};
pub use nbt::{
    level_name_from_nbt, list_servers, read_level_name, save_servers, servers_from_nbt,
    servers_to_nbt, ServerEntry,
};
pub use packs::{
    delete_screenshot, list_named_files, list_resourcepacks, list_shaders, read_active_shader,
    read_enabled_resourcepacks, read_screenshot_data_url, set_active_shader,
    write_enabled_resourcepacks, ResourcePackInfo, ShaderInfo,
};
pub use saves::{
    backup_all_saves_with_retention, backup_save, delete_save, list_saves, prune_save_backups,
    SaveInfo,
};
