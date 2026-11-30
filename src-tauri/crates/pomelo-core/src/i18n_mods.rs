//! 常见 Minecraft 模组/光影/资源包中英双语映射（离线内置，无外部 API 侵权风险）。

pub struct ModI18nEntry {
    pub slug: &'static str,
    pub zh: &'static str,
    pub keywords: &'static [&'static str],
}

const ENTRIES: &[ModI18nEntry] = &[
    ModI18nEntry { slug: "sodium", zh: "钠（Sodium）", keywords: &["钠", "帧率", "渲染优化"] },
    ModI18nEntry { slug: "lithium", zh: "锂（Lithium）", keywords: &["锂", "服务端优化"] },
    ModI18nEntry { slug: "phosphor", zh: "磷（Phosphor）", keywords: &["磷", "光照优化"] },
    ModI18nEntry { slug: "starlight", zh: "星光（Starlight）", keywords: &["星光", "光照引擎"] },
    ModI18nEntry { slug: "iris", zh: "Iris 光影加载器", keywords: &["光影", "iris"] },
    ModI18nEntry { slug: "oculus", zh: "Oculus 光影（Forge）", keywords: &["oculus", "光影"] },
    ModI18nEntry { slug: "embeddium", zh: "Embeddium（Forge 钠移植）", keywords: &["embeddium", "钠"] },
    ModI18nEntry { slug: "rubidium", zh: "铷（Rubidium）", keywords: &["铷", "rubidium"] },
    ModI18nEntry { slug: "ferrite-core", zh: "铁氧体磁芯（内存优化）", keywords: &["铁氧体", "内存优化"] },
    ModI18nEntry { slug: "modernfix", zh: "ModernFix（加载与内存优化）", keywords: &["modernfix", "修复"] },
    ModI18nEntry { slug: "immediatelyfast", zh: "立即加速（ImmediatelyFast）", keywords: &["immediatelyfast"] },
    ModI18nEntry { slug: "entityculling", zh: "实体剔除（EntityCulling）", keywords: &["实体剔除"] },
    ModI18nEntry { slug: "krypton", zh: "氪（Krypton 网络优化）", keywords: &["氪", "网络优化"] },
    ModI18nEntry { slug: "c2me-fabric", zh: "C2ME 并发区块生成", keywords: &["c2me", "并发区块"] },
    ModI18nEntry { slug: "noisium", zh: "Noisium 世界生成优化", keywords: &["noisium"] },
    ModI18nEntry { slug: "indium", zh: "铟（Indium 渲染兼容层）", keywords: &["铟", "indium"] },
    ModI18nEntry { slug: "fabric-api", zh: "Fabric API（前置库）", keywords: &["fabric api", "前置"] },
    ModI18nEntry { slug: "qsl", zh: "Quilt 标准库（QSL/QFAPI）", keywords: &["quilt", "qsl"] },
    ModI18nEntry { slug: "architectury-api", zh: "Architectury API（跨加载器前置）", keywords: &["architectury"] },
    ModI18nEntry { slug: "cloth-config", zh: "Cloth Config（配置库）", keywords: &["cloth", "配置"] },
    ModI18nEntry { slug: "modmenu", zh: "模组菜单（Mod Menu）", keywords: &["模组菜单", "modmenu"] },
    ModI18nEntry { slug: "jei", zh: "JEI 物品管理器", keywords: &["jei", "物品管理", "合成表"] },
    ModI18nEntry { slug: "roughly-enough-items", zh: "REI 物品管理器", keywords: &["rei", "合成表"] },
    ModI18nEntry { slug: "emi", zh: "EMI 物品管理器", keywords: &["emi", "合成表"] },
    ModI18nEntry { slug: "jade", zh: "Jade 玉（方块信息显示）", keywords: &["jade", "玉", "方块信息"] },
    ModI18nEntry { slug: "wthit", zh: "WTHIT（这是什么插件）", keywords: &["wthit"] },
    ModI18nEntry { slug: "appleskin", zh: "苹果皮（AppleSkin 饱食度）", keywords: &["苹果皮", "饱食度"] },
    ModI18nEntry { slug: "xaeros-minimap", zh: "Xaero 的小地图", keywords: &["小地图", "xaero"] },
    ModI18nEntry { slug: "xaeros-world-map", zh: "Xaero 的世界地图", keywords: &["世界地图", "大地图"] },
    ModI18nEntry { slug: "journeymap", zh: "旅行地图（JourneyMap）", keywords: &["旅行地图", "journeymap"] },
    ModI18nEntry { slug: "create", zh: "机械动力（Create）", keywords: &["机械动力", "create"] },
    ModI18nEntry { slug: "create-fabric", zh: "机械动力 Fabric 版", keywords: &["机械动力"] },
    ModI18nEntry { slug: "botania", zh: "植物魔法（Botania）", keywords: &["植物魔法", "植魔"] },
    ModI18nEntry { slug: "applied-energistics-2", zh: "应用能源 2（AE2）", keywords: &["应用能源", "ae2"] },
    ModI18nEntry { slug: "refined-storage", zh: "精致存储（Refined Storage）", keywords: &["精致存储", "rs"] },
    ModI18nEntry { slug: "mekanism", zh: "通用机械（Mekanism）", keywords: &["通用机械", "mek"] },
    ModI18nEntry { slug: "thermal-expansion", zh: "热力膨胀（Thermal Expansion）", keywords: &["热力膨胀"] },
    ModI18nEntry { slug: "farmers-delight", zh: "农夫乐事（Farmer's Delight）", keywords: &["农夫乐事", "种田"] },
    ModI18nEntry { slug: "twilightforest", zh: "暮色森林（Twilight Forest）", keywords: &["暮色森林", "暮色"] },
    ModI18nEntry { slug: "aether", zh: "天境 / 以太（The Aether）", keywords: &["天境", "以太"] },
    ModI18nEntry { slug: "alexs-mobs", zh: "Alex 的生物", keywords: &["alex生物", "生物"] },
    ModI18nEntry { slug: "ice-and-fire-dragons", zh: "冰与火之歌（Ice and Fire）", keywords: &["冰与火", "龙"] },
    ModI18nEntry { slug: "tinkers-construct", zh: "匠魂（Tinkers' Construct）", keywords: &["匠魂"] },
    ModI18nEntry { slug: "waystones", zh: "传送石碑（Waystones）", keywords: &["传送石碑", "传送碑"] },
    ModI18nEntry { slug: "sophisticated-backpacks", zh: "精妙背包", keywords: &["精妙背包", "背包"] },
    ModI18nEntry { slug: "travelers-backpack", zh: "旅行者背包", keywords: &["旅行者背包"] },
    ModI18nEntry { slug: "curios", zh: "饰品栏（Curios API）", keywords: &["饰品栏"] },
    ModI18nEntry { slug: "trinkets", zh: "饰品栏（Trinkets）", keywords: &["饰品栏"] },
    ModI18nEntry { slug: "mouse-tweaks", zh: "鼠标手势（Mouse Tweaks）", keywords: &["鼠标手势", "整理"] },
    ModI18nEntry { slug: "inventory-profiles-next", zh: "一键背包整理（IPN）", keywords: &["背包整理", "一键整理"] },
    ModI18nEntry { slug: "litematica", zh: "投影（Litematica）", keywords: &["投影", "建筑投影"] },
    ModI18nEntry { slug: "tweakeroo", zh: "Tweakeroo（客户端实用增强）", keywords: &["tweakeroo", "灵魂出窍"] },
    ModI18nEntry { slug: "minihud", zh: "MiniHUD（迷你信息显示）", keywords: &["minihud"] },
    ModI18nEntry { slug: "malilib", zh: "MaLiLib（Masa 系前置）", keywords: &["malilib", "masa"] },
    ModI18nEntry { slug: "replaymod", zh: "回放模组（Replay Mod）", keywords: &["回放", "录像"] },
    ModI18nEntry { slug: "simple-voice-chat", zh: "简单语音聊天", keywords: &["语音", "语音聊天"] },
    ModI18nEntry { slug: "sound-physics-remastered", zh: "真实声学物理", keywords: &["声学", "回声"] },
    ModI18nEntry { slug: "distanthorizons", zh: "遥远的地平线（LOD 超远视距）", keywords: &["地平线", "远景", "lod"] },
    ModI18nEntry { slug: "fresh-animations", zh: "灵动生物动画（Fresh Animations）", keywords: &["灵动动画", "生物动画"] },
    ModI18nEntry { slug: "complementary-reimagined", zh: "Complementary Reimagined 光影", keywords: &["互补光影", "光影"] },
    ModI18nEntry { slug: "complementary-unbound", zh: "Complementary Unbound 光影", keywords: &["互补光影"] },
    ModI18nEntry { slug: "bsl-shaders", zh: "BSL 光影", keywords: &["bsl"] },
    ModI18nEntry { slug: "solas-shader", zh: "Solas 光影", keywords: &["solas"] },
    ModI18nEntry { slug: "make-up-ultra-fast", zh: "MakeUp 超快轻量光影", keywords: &["轻量光影"] },
    ModI18nEntry { slug: "zoomify", zh: "Zoomify 望远镜缩放", keywords: &["放大", "缩放"] },
    ModI18nEntry { slug: "ok-zoomer", zh: "Ok Zoomer 缩放", keywords: &["放大", "缩放"] },
    ModI18nEntry { slug: "dynamic-fps", zh: "后台动态降帧（Dynamic FPS）", keywords: &["后台降帧", "省电"] },
    ModI18nEntry { slug: "lambdynamiclights", zh: "动态光源（LambDynamicLights）", keywords: &["动态光源"] },
    ModI18nEntry { slug: "continuity", zh: "连接纹理（Continuity）", keywords: &["连接纹理", "玻璃连接"] },
    ModI18nEntry { slug: "geckolib", zh: "GeckoLib（动画前置）", keywords: &["geckolib"] },
    ModI18nEntry { slug: "patchouli", zh: "帕秋莉手册（Patchouli）", keywords: &["帕秋莉", "手册"] },
    ModI18nEntry { slug: "jade-addons", zh: "Jade 扩展兼容", keywords: &["jade扩展"] },
    ModI18nEntry { slug: "balm", zh: "Balm（Blay 系前置）", keywords: &["balm"] },
    ModI18nEntry { slug: "kotlin-for-forge", zh: "Kotlin for Forge 前置", keywords: &["kotlin"] },
    ModI18nEntry { slug: "fabric-language-kotlin", zh: "Fabric Language Kotlin 前置", keywords: &["kotlin"] },
    ModI18nEntry { slug: "yungs-api", zh: "YUNG's API（地牢结构前置）", keywords: &["yung"] },
    ModI18nEntry { slug: "terralith", zh: "Terralith（原版地形大修）", keywords: &["地形", "terralith"] },
    ModI18nEntry { slug: "incendium", zh: "Incendium（下界重制）", keywords: &["下界", "地狱重制"] },
    ModI18nEntry { slug: "nullscape", zh: "Nullscape（末地重制）", keywords: &["末地"] },
    ModI18nEntry { slug: "carry-on", zh: "搬运箱子/生物（Carry On）", keywords: &["搬箱子", "抱起"] },
    ModI18nEntry { slug: "corpse", zh: "尸体 / 死亡墓碑（Corpse）", keywords: &["墓碑", "尸体"] },
    ModI18nEntry { slug: "gravestone-mod", zh: "墓碑模组（Gravestone）", keywords: &["墓碑"] },
    ModI18nEntry { slug: "fallingtree", zh: "一键砍树（FallingTree）", keywords: &["砍树", "一键砍树"] },
    ModI18nEntry { slug: "veinminer", zh: "连锁挖矿（VeinMiner）", keywords: &["连锁挖矿", "连锁"] },
    ModI18nEntry { slug: "ftb-ultimine-fabric", zh: "FTB 连锁挖矿", keywords: &["连锁挖矿", "连锁"] },
    ModI18nEntry { slug: "biomes-o-plenty", zh: "超多生物群系（BoP）", keywords: &["生物群系"] },
    ModI18nEntry { slug: "oh-the-biomes-weve-gone", zh: "BWG 更多生物群系", keywords: &["生物群系"] },
    ModI18nEntry { slug: "controlling", zh: "键位搜索（Controlling）", keywords: &["键位", "按键冲突"] },
    ModI18nEntry { slug: "chat-heads", zh: "聊天栏头像（Chat Heads）", keywords: &["聊天头像"] },
    ModI18nEntry { slug: "skin-layers-3d", zh: "3D 皮肤层", keywords: &["3d皮肤"] },
    ModI18nEntry { slug: "not-enough-animations", zh: "更多人物动作", keywords: &["人物动作"] },
    ModI18nEntry { slug: "eating-animation", zh: "进食动画", keywords: &["吃东西动画"] },
    ModI18nEntry { slug: "tooltipfix", zh: "物品提示框防溢出", keywords: &["提示框"] },
    ModI18nEntry { slug: "i18nupdatemod", zh: "自动汉化更新（I18nUpdateMod）", keywords: &["汉化", "中文"] },
    ModI18nEntry { slug: "carpet", zh: "地毯模组（Carpet）", keywords: &["地毯", "假人", "生电"] },
    ModI18nEntry { slug: "carpet-extra", zh: "地毯扩展（Carpet Extra）", keywords: &["地毯扩展"] },
    ModI18nEntry { slug: "essential", zh: "Essential 联机社交", keywords: &["联机"] },
    ModI18nEntry { slug: "worldedit", zh: "创世神（WorldEdit）", keywords: &["创世神", "建筑"] },
    ModI18nEntry { slug: "axiom", zh: "Axiom 现代化建筑工具", keywords: &["建筑工具", "创世神"] },
];

/// 把中文搜索关键词转为英文搜索词，方便 Modrinth / CurseForge 双语搜索。
pub fn translate_query(query: &str) -> String {
    let q = query.trim();
    if q.is_empty() || q.is_ascii() {
        return q.to_string();
    }
    let lower = q.to_lowercase();
    for e in ENTRIES {
        if e.zh.to_lowercase().contains(&lower)
            || e.keywords.iter().any(|k| lower.contains(&k.to_lowercase()) || k.to_lowercase().contains(&lower))
        {
            return e.slug.replace('-', " ");
        }
    }
    q.to_string()
}

/// 根据项目 slug 或英文名查询内置中文译名。
pub fn zh_name_for(slug: &str, name: &str) -> Option<&'static str> {
    let s = slug.trim().to_ascii_lowercase();
    if let Some(found) = ENTRIES.iter().find(|e| e.slug == s) {
        return Some(found.zh);
    }
    let n = name.trim().to_ascii_lowercase().replace(' ', "-");
    ENTRIES.iter().find(|e| e.slug == n).map(|e| e.zh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_chinese_mod_queries_and_names() {
        assert_eq!(translate_query("机械动力"), "create");
        assert_eq!(translate_query("钠"), "sodium");
        assert_eq!(translate_query("sodium"), "sodium");
        assert_eq!(zh_name_for("sodium", "Sodium"), Some("钠（Sodium）"));
    }
}
