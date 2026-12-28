//! 端到端集成测试：通过公开 API 验证「扫描 → 术语复用 → AI 提示词 → 写回备份 → 资源包导出」主流程，
//! 以及术语库持久化、CSV 导入、Skills 修改与主题 / 版本 / 平台预设等基础能力。

use caimeng_workshop::ai;
use caimeng_workshop::csv_import::import_csv_glossary;
use caimeng_workshop::db::Database;
use caimeng_workshop::exporter;
use caimeng_workshop::model::{
    AppSettings, ContentKind, NewGlossaryEntry, ProviderKind, TranslationStatus, MC_VERSIONS,
};
use caimeng_workshop::prompts::BUILTIN_SKILLS;
use caimeng_workshop::scanner::{scan_path, ScanOptions};
use caimeng_workshop::skills::SkillStore;
use caimeng_workshop::themes::{theme_by_id, THEMES};
use caimeng_workshop::util::mc_pack_format;
use caimeng_workshop::writer::{execute_writeback, plan_writeback};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// 简易临时目录，测试结束时自动清理。
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "caimeng-it-{}-{}-{}",
            name,
            std::process::id(),
            chrono::Local::now()
                .timestamp_nanos_opt()
                .unwrap_or_default()
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

fn make_zip(path: &Path, files: &[(&str, &str)]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let file = File::create(path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, content) in files {
        zip.start_file(*name, options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn zip_text(path: &Path, entry: &str) -> String {
    let file = File::open(path).unwrap();
    let mut archive = ZipArchive::new(file).unwrap();
    let mut out = String::new();
    archive
        .by_name(entry)
        .unwrap_or_else(|_| panic!("压缩包中缺少 {entry}"))
        .read_to_string(&mut out)
        .unwrap();
    out
}

#[test]
fn scans_pack_reuses_glossary_writes_back_with_backup_and_exports_resource_pack() {
    let tmp = TempDir::new("pack");
    let root = tmp.path().join("modpack");
    fs::create_dir_all(&root).unwrap();

    // 现代模组 jar：语言文件在压缩包内，只能导出为资源包
    make_zip(
        &root.join("mods/example.jar"),
        &[
            (
                "META-INF/mods.toml",
                "modLoader=\"javafml\"\n[[mods]]\nmodId=\"example\"\nversion=\"2.0\"\ndisplayName=\"Example Magic\"\n[[dependencies.example]]\nmodId=\"minecraft\"\nversionRange=\"[1.20.1,1.21)\"\n",
            ),
            (
                "assets/example/lang/en_us.json",
                r#"{"item.example.wand":"Magic Wand","item.example.ore":"Mystic Ore","item.example.id":"example:wand"}"#,
            ),
        ],
    );

    // FTB Quests 任务书：磁盘文件，可写回
    let quest_path = root.join("config/ftbquests/quests/chapters/start.snbt");
    let quest_original = "{\n\tid: \"start\"\n\ttitle: \"A New Beginning\"\n\tdescription: [\"Craft a wooden pickaxe.\", \"Then mine stone.\"]\n\ticon: \"minecraft:wooden_pickaxe\"\n}\n";
    write(&quest_path, quest_original);

    // KubeJS 脚本：磁盘文件，可写回
    let script_path = root.join("kubejs/server_scripts/welcome.js");
    let script_original =
        "PlayerEvents.loggedIn(event => {\n    event.player.tell(\"Welcome to the server!\");\n});\n";
    write(&script_path, script_original);

    // 光影包 zip
    make_zip(
        &root.join("shaderpacks/glow.zip"),
        &[("shaders/lang/en_us.lang", "option.shadow=Shadow Quality\n")],
    );

    let mut result = scan_path(&root, &ScanOptions::default()).unwrap();
    for kind in [
        ContentKind::Mod,
        ContentKind::QuestBook,
        ContentKind::KubeJs,
        ContentKind::ShaderPack,
    ] {
        assert!(result.has_kind(kind), "未识别内容类型 {kind:?}");
    }

    let quest_pkg = result
        .packages
        .iter()
        .find(|p| p.kind == ContentKind::QuestBook)
        .unwrap()
        .clone();
    assert_eq!(quest_pkg.units.len(), 3);
    assert!(quest_pkg.units.iter().all(|u| u.is_disk_writable()));

    let script_pkg = result
        .packages
        .iter()
        .find(|p| p.kind == ContentKind::KubeJs)
        .unwrap()
        .clone();
    assert_eq!(script_pkg.units.len(), 1);

    let mod_pkg = result
        .packages
        .iter()
        .find(|p| p.kind == ContentKind::Mod)
        .unwrap()
        .clone();
    assert_eq!(mod_pkg.units.len(), 2);
    assert!(mod_pkg
        .units
        .iter()
        .all(|u| u.is_archive && u.pack_path.is_some()));

    // 数据目录固定在“程序运行目录”下的 caimeng_data
    let data_dir = tmp.path().join("caimeng_data");
    let mut db = Database::open_in(&data_dir).unwrap();
    assert_eq!(db.path(), data_dir.join("glossary.sqlite3"));

    // CSV 术语表 → SQLite → 翻译前复用列表
    let csv = "source,target,category\nMagic Wand,魔法法杖,物品\nMystic Ore,神秘矿石,物品\nShadow Quality,阴影质量,光影\n";
    let csv_result = import_csv_glossary(csv).unwrap();
    assert_eq!(csv_result.entries.len(), 3);
    assert_eq!(db.import_glossary(&csv_result.entries).unwrap(), 3);

    let reuse = db.glossary_for_reuse().unwrap();
    assert_eq!(reuse.len(), 3);
    assert!(reuse
        .iter()
        .any(|e| e.source == "Magic Wand" && e.target == "魔法法杖"));

    // 术语复用：命中的单元在调用 AI 之前直接填充译文
    let lookup: HashMap<String, String> = reuse
        .iter()
        .map(|e| (e.source.to_lowercase(), e.target.clone()))
        .collect();
    let mut reused = 0usize;
    for pkg in &mut result.packages {
        for unit in &mut pkg.units {
            if let Some(target) = lookup.get(&unit.source.to_lowercase()) {
                unit.target = target.clone();
                unit.status = TranslationStatus::GlossaryReused;
                unit.glossary_reused = true;
                reused += 1;
            }
        }
    }
    assert_eq!(reused, 3, "三条术语应被直接复用");

    // 提示词中同时注入已启用技能、自定义提示词与命中的术语
    let mut settings = AppSettings::default();
    settings.mc_version = "1.20.1".to_string();
    settings.export_approved_only = true;
    let skills = SkillStore::load_or_init(&data_dir).unwrap();
    let (system, user) = ai::build_prompt(
        &settings,
        ContentKind::Mod,
        skills.skills(),
        &reuse,
        &mod_pkg.units,
    );
    assert!(system.contains("Magic Wand => 魔法法杖"));
    assert!(system.contains("Mystic Ore => 神秘矿石"));
    assert!(system.contains("已启用技能"));
    assert!(system.contains("译者自定义提示词"));
    assert!(user.contains("item.example.wand"));
    assert!(!user.contains("item.example.id"));

    // ---------- 任务书写回：先计划，确认后执行，写回前必须备份 ----------
    let quest_pkg_id = quest_pkg.id.clone();
    {
        let pkg = result
            .packages
            .iter_mut()
            .find(|p| p.id == quest_pkg_id)
            .unwrap();
        for unit in &mut pkg.units {
            unit.target = format!("【译】{}", unit.source);
            unit.status = TranslationStatus::Approved;
        }
    }
    let script_pkg_id = script_pkg.id.clone();
    {
        let pkg = result
            .packages
            .iter_mut()
            .find(|p| p.id == script_pkg_id)
            .unwrap();
        pkg.units[0].target = "欢迎来到服务器！".to_string();
        pkg.units[0].status = TranslationStatus::Approved;
    }

    // 只写回任务书这一个包
    let plan = plan_writeback(&result, &db, Some(&quest_pkg_id)).unwrap();
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.total_units, 3);
    assert!(plan.backup_root.starts_with(db.backup_dir()));
    // 生成计划阶段不得修改原文件
    assert_eq!(fs::read_to_string(&quest_path).unwrap(), quest_original);

    let report = execute_writeback(&plan).unwrap();
    assert_eq!(report.files_written, 1);
    assert_eq!(report.units_written, 3);
    assert!(report.manifest_path.exists());

    // 备份文件与写回前的原文完全一致
    let backup_file = plan.backup_root.join(&plan.files[0].backup_rel);
    assert_eq!(fs::read_to_string(&backup_file).unwrap(), quest_original);

    let written = fs::read_to_string(&quest_path).unwrap();
    assert!(written.contains("【译】A New Beginning"));
    assert!(written.contains("【译】Craft a wooden pickaxe."));
    assert!(written.contains("【译】Then mine stone."));
    assert!(!written.contains("title: \"A New Beginning\""));

    // 未被选中的 KubeJS 文件保持原样
    assert_eq!(fs::read_to_string(&script_path).unwrap(), script_original);

    // ---------- 模组汉化 → 导出汉化资源包 zip ----------
    let mod_id = mod_pkg.id.clone();
    {
        let pkg = result.packages.iter_mut().find(|p| p.id == mod_id).unwrap();
        for unit in &mut pkg.units {
            unit.target = format!("译：{}", unit.source);
            unit.status = TranslationStatus::Approved;
        }
    }
    let out_dir = data_dir.join("exports");
    let export_report =
        exporter::export_packages(&result, &[mod_id.clone()], &settings, &out_dir).unwrap();
    assert_eq!(export_report.archives.len(), 1);
    assert_eq!(export_report.total_entries, 2);
    let archive_path = &export_report.archives[0].path;
    assert!(archive_path.exists());
    assert_eq!(archive_path.parent().unwrap(), out_dir.as_path());

    let meta: serde_json::Value =
        serde_json::from_str(&zip_text(archive_path, "pack.mcmeta")).unwrap();
    assert_eq!(meta["pack"]["pack_format"], 15);

    let lang: serde_json::Value =
        serde_json::from_str(&zip_text(archive_path, "assets/example/lang/zh_cn.json")).unwrap();
    assert_eq!(lang["item.example.wand"], "译：Magic Wand");
    assert_eq!(lang["item.example.ore"], "译：Mystic Ore");
    assert!(lang.get("item.example.id").is_none());
}

#[test]
fn glossary_csv_import_persists_in_sqlite_and_supports_review_workflow() {
    let tmp = TempDir::new("glossary");
    let data_dir = tmp.path().join("caimeng_data");

    // 不包含分类列：导入后默认分类为「CSV 导入」，仅 Ender Pearl 归入「物品」
    let csv = "原文,译文\nDiamond Pickaxe,钻石镐\nRedstone,红石\nNether Portal,下界传送门\n";

    {
        let mut db = Database::open_in(&data_dir).unwrap();
        assert_eq!(db.path(), data_dir.join("glossary.sqlite3"));
        let parsed = import_csv_glossary(csv).unwrap();
        assert_eq!(parsed.entries.len(), 3);
        assert_eq!(db.import_glossary(&parsed.entries).unwrap(), 3);

        // 未审核的条目不会进入“翻译前复用”列表
        let mut pending = NewGlossaryEntry::new("Ender Pearl", "末影珍珠");
        pending.approved = false;
        pending.category = "物品".to_string();
        pending.origin = "review".to_string();
        db.upsert_glossary(&pending).unwrap();

        let stats = db.glossary_stats().unwrap();
        assert_eq!(stats.total, 4);
        assert_eq!(stats.approved, 3);

        let reuse = db.glossary_for_reuse().unwrap();
        assert_eq!(reuse.len(), 3);
        assert!(reuse.iter().all(|e| e.approved));
        assert!(!reuse.iter().any(|e| e.source == "Ender Pearl"));

        // 审核历史写入 SQLite
        db.record_review("unit-1", "Ender Pearl", "旧译", "末影珍珠", "approve")
            .unwrap();
        assert_eq!(db.history_count().unwrap(), 1);
    }

    assert!(data_dir.join("glossary.sqlite3").exists());

    // 重新打开数据库，验证数据已持久化
    let db = Database::open_in(&data_dir).unwrap();
    let all = db.list_glossary("", false).unwrap();
    assert_eq!(all.len(), 4);

    // 搜索不区分大小写，并覆盖原文 / 译文 / 分类字段
    let by_source = db.list_glossary("diamond", false).unwrap();
    assert_eq!(by_source.len(), 1);
    assert_eq!(by_source[0].target, "钻石镐");
    let by_target = db.list_glossary("下界", false).unwrap();
    assert_eq!(by_target.len(), 1);
    assert_eq!(by_target[0].source, "Nether Portal");
    let by_category = db.list_glossary("物品", false).unwrap();
    assert_eq!(by_category.len(), 1);
    assert_eq!(by_category[0].source, "Ender Pearl");

    // 修改术语：审核通过后立即进入复用列表
    let mut pearl = all
        .iter()
        .find(|e| e.source == "Ender Pearl")
        .unwrap()
        .clone();
    assert!(!pearl.approved);
    pearl.approved = true;
    pearl.target = "末影珍珠（已审核）".to_string();
    db.update_glossary(&pearl).unwrap();

    let reuse = db.glossary_for_reuse().unwrap();
    assert_eq!(reuse.len(), 4);
    assert!(reuse.iter().any(|e| e.target == "末影珍珠（已审核）"));

    // 删除术语
    let redstone = all.iter().find(|e| e.source == "Redstone").unwrap();
    db.delete_glossary(redstone.id).unwrap();
    let stats = db.glossary_stats().unwrap();
    assert_eq!(stats.total, 3);
    assert_eq!(stats.approved, 3);
}

#[test]
fn builtin_skills_are_editable_resettable_and_importable() {
    let tmp = TempDir::new("skills");
    let data_dir = tmp.path().join("caimeng_data");
    let mut store = SkillStore::load_or_init(&data_dir).unwrap();

    assert!(BUILTIN_SKILLS.len() >= 6, "至少内置 6 个技能");
    assert!(store.skills().len() >= BUILTIN_SKILLS.len());
    for def in BUILTIN_SKILLS {
        let skill = store.get(def.id).expect("内置技能缺失");
        assert!(skill.built_in);
        assert!(
            Path::new(&skill.path).exists(),
            "内置技能 {} 未落盘到 skills 目录",
            def.id
        );
        assert!(skill.path.contains("skills"));
    }

    // 修改内置技能并持久化到磁盘
    let def = &BUILTIN_SKILLS[0];
    let mut edited = store.get(def.id).unwrap().clone();
    edited.content = "这是被用户修改过的内置技能内容。".to_string();
    store.save(&mut edited).unwrap();

    let mut reloaded = SkillStore::load_or_init(&data_dir).unwrap();
    assert_eq!(
        reloaded.get(def.id).unwrap().content,
        "这是被用户修改过的内置技能内容。"
    );

    // 重置恢复内置默认内容
    reloaded.reset_builtin(def.id).unwrap();
    assert_eq!(reloaded.get(def.id).unwrap().content, def.content.trim());

    // 内置技能不可删除
    assert!(reloaded.delete_custom(def.id).is_err());
    assert!(reloaded.get(def.id).is_some());

    // 导入外部 Markdown 技能（带 front matter）
    let import_src = tmp.path().join("my-style.md");
    fs::write(
        &import_src,
        "---\nid: my-style\nname: 我的风格\ncategory: mod\ndescription: 统一译名风格\n---\n请保持物品名称简短、自然。\n",
    )
    .unwrap();
    let imported = reloaded.import_file(&import_src).unwrap();
    assert!(!imported.built_in);
    assert_eq!(imported.id, "my-style");
    assert_eq!(imported.category, ContentKind::Mod);
    assert!(reloaded.get("my-style").is_some());

    // 再次导入同名技能时自动避让 ID
    let second = reloaded.import_file(&import_src).unwrap();
    assert_eq!(second.id, "my-style-2");

    // 新建并删除自定义技能
    let custom = reloaded
        .create_custom("任务书润色", ContentKind::QuestBook)
        .unwrap();
    assert!(!custom.built_in);
    assert!(reloaded.get(&custom.id).is_some());
    reloaded.delete_custom(&custom.id).unwrap();
    assert!(reloaded.get(&custom.id).is_none());

    // 启用 / 停用只影响注入给 AI 的技能集合
    reloaded.apply_enabled(&["my-style".to_string()]);
    assert_eq!(reloaded.enabled_ids(), vec!["my-style".to_string()]);
    let relevant = reloaded.relevant_enabled(ContentKind::Mod);
    assert_eq!(relevant.len(), 1);
    assert_eq!(relevant[0].id, "my-style");
    assert!(reloaded.relevant_enabled(ContentKind::QuestBook).is_empty());
}

#[test]
fn ships_multiple_themes_and_covers_supported_versions_and_providers() {
    // 至少 5 套互不相同的主题
    assert!(THEMES.len() >= 5, "至少需要 5 套主题");
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let mut accents = HashSet::new();
    for theme in THEMES {
        assert!(ids.insert(theme.id));
        assert!(names.insert(theme.name));
        assert!(accents.insert(theme.palette.accent.to_array()));
        assert_eq!(theme_by_id(theme.id).id, theme.id);
        let p = theme.p();
        assert_ne!(p.bg, p.text, "主题 {} 背景与文字颜色不能相同", theme.id);
        assert_ne!(p.accent, p.bg, "主题 {} 强调色不能与背景相同", theme.id);
        assert_ne!(p.bg, p.card, "主题 {} 背景与卡片颜色不能相同", theme.id);
    }
    assert!(THEMES.iter().any(|t| t.is_dark));
    assert!(THEMES.iter().any(|t| !t.is_dark));
    assert_eq!(theme_by_id("missing-theme").id, THEMES[0].id);

    // MC 1.12.2 → 最新版本的版本预设与 pack_format 换算
    assert!(MC_VERSIONS.contains(&"1.12.2"));
    assert!(MC_VERSIONS.iter().any(|v| v.starts_with("1.21")));
    assert_eq!(mc_pack_format("1.12.2"), 3);
    assert_eq!(mc_pack_format("1.20.1"), 15);
    assert_eq!(mc_pack_format("1.21.1"), 34);
    assert_eq!(mc_pack_format("1.21.4"), 46);
    assert!(mc_pack_format("1.21.8+") >= mc_pack_format("1.21.4"));
    assert!(mc_pack_format("自动检测") >= mc_pack_format("1.21.1"));

    // 12 个 AI 平台预设，覆盖云端与本地部署
    assert_eq!(ProviderKind::ALL.len(), 12);
    let mut provider_ids = HashSet::new();
    for kind in ProviderKind::ALL {
        assert!(
            provider_ids.insert(kind.id()),
            "平台 ID 重复：{}",
            kind.id()
        );
        assert_eq!(ProviderKind::from_id(kind.id()), Some(kind));
        assert!(!kind.default_base_url().is_empty());
        assert!(!kind.default_model().is_empty());
    }
    assert!(ProviderKind::ALL.iter().any(|p| p.is_local()));
    assert!(ProviderKind::ALL.iter().any(|p| !p.is_local()));
    assert!(ProviderKind::Ollama.is_local());
    assert!(ProviderKind::OpenAi
        .default_base_url()
        .starts_with("https://"));

    // 7 类可扫描内容
    assert_eq!(ContentKind::ALL.len(), 7);
    for kind in ContentKind::ALL {
        assert_eq!(ContentKind::from_prompt_key(kind.prompt_key()), Some(kind));
    }
}

#[test]
fn external_pack_reuse_skips_ai_and_exports_credits_and_license() {
    use caimeng_workshop::external_pack::{
        apply_external_reuse, import_and_store, ImportOptions, CFPA_LICENSE,
    };

    let tmp = TempDir::new("external");
    let root = tmp.path().join("modpack");
    fs::create_dir_all(&root).unwrap();
    make_zip(
        &root.join("mods/example.jar"),
        &[(
            "assets/example/lang/en_us.json",
            r#"{"item.example.wand":"Magic Wand","item.example.ore":"Mystic Ore","item.example.keep":"Keep Me"}"#,
        )],
    );

    // 模拟 CFPA 开源汉化资源包快照：仅包含 zh_cn 译文（不含 en_us 原文）
    let pack_zip = tmp.path().join("cfpa-pack.zip");
    make_zip(
        &pack_zip,
        &[
            (
                "assets/example/lang/zh_cn.json",
                r#"{"item.example.wand":"魔法法杖","item.example.ore":"神秘矿石","item.example.absent":"未命中词条"}"#,
            ),
            (
                "pack.mcmeta",
                r#"{"pack":{"pack_format":15,"description":"CFPA snapshot"}}"#,
            ),
        ],
    );

    let data_dir = tmp.path().join("caimeng_data");
    let mut db = Database::open_in(&data_dir).unwrap();
    let report = import_and_store(
        &mut db,
        &pack_zip,
        &ImportOptions::cfpa("en_us", "zh_cn", "Snapshot-test", "cfpa-pack.zip"),
    )
    .unwrap();
    assert_eq!(report.source.entries, 3);
    assert_eq!(report.source.license, CFPA_LICENSE);
    assert!(report.source.attribution.contains("CFPA"));

    let entries = db.external_entries_for_reuse("en_us").unwrap();
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().all(|entry| entry.is_cfpa));

    let mut result = scan_path(&root, &ScanOptions::default()).unwrap();
    let reused = apply_external_reuse(&mut result, &entries);
    assert_eq!(reused, 2, "命名空间 + 语言键命中的两条应直接复用");

    let mod_pkg = result
        .packages
        .iter()
        .find(|p| p.kind == ContentKind::Mod)
        .unwrap()
        .clone();
    let wand = mod_pkg
        .units
        .iter()
        .find(|u| u.key == "item.example.wand")
        .unwrap();
    assert_eq!(wand.target, "魔法法杖");
    assert_eq!(wand.status, TranslationStatus::ExternalReused);
    assert!(wand.note.contains("CFPA"));
    let keep = mod_pkg
        .units
        .iter()
        .find(|u| u.key == "item.example.keep")
        .unwrap();
    assert_eq!(keep.status, TranslationStatus::Pending);
    assert!(keep.target.is_empty());

    // 命中外部复用的条目已有译文，不会进入 AI 批次；只有未命中的条目需要提交
    let pending: Vec<_> = mod_pkg
        .units
        .iter()
        .filter(|u| !u.has_translation() && u.status != TranslationStatus::Skipped)
        .cloned()
        .collect();
    assert_eq!(pending.len(), 1);
    let settings = AppSettings::default();
    let skills = SkillStore::load_or_init(&data_dir).unwrap();
    let (_system, user) = ai::build_prompt(
        &settings,
        ContentKind::Mod,
        skills.skills(),
        &[],
        &pending,
    );
    assert!(user.contains("item.example.keep"));
    assert!(!user.contains("item.example.wand"));
    assert!(!user.contains("item.example.ore"));

    // 导出资源包：外部复用译文可导出，并附带 CREDITS.txt 与许可信息
    let out_dir = data_dir.join("exports");
    let export_report =
        exporter::export_packages(&result, &[mod_pkg.id.clone()], &settings, &out_dir).unwrap();
    assert_eq!(export_report.total_entries, 2);
    let archive_path = &export_report.archives[0].path;
    let lang: serde_json::Value = serde_json::from_str(&zip_text(
        archive_path,
        "assets/example/lang/zh_cn.json",
    ))
    .unwrap();
    assert_eq!(lang["item.example.wand"], "魔法法杖");
    assert_eq!(lang["item.example.ore"], "神秘矿石");

    let credits = zip_text(archive_path, "CREDITS.txt");
    assert!(credits.contains("CFPAOrg/Minecraft-Mod-Language-Package"));
    assert!(credits.contains("CC BY-NC-SA 4.0"));
    assert!(credits.contains("https://creativecommons.org/licenses/by-nc-sa/4.0/"));
    assert!(credits.contains("贡献者页面"));
    assert!(credits.contains("https://github.com/CFPAOrg/Minecraft-Mod-Language-Package/graphs/contributors"));
    assert!(credits.contains("LICENSE-CFPA.txt"));
    assert!(credits.contains("相同方式共享"));
    assert!(credits.contains("非商业性使用"));
    assert!(credits.contains("修改说明"));
    assert!(credits.contains("免责声明"));

    let cfpa_license_text = zip_text(archive_path, "LICENSE-CFPA.txt");
    assert!(cfpa_license_text.contains("Attribution-NonCommercial-ShareAlike 4.0 International"));
    assert!(cfpa_license_text.contains("NonCommercial"));

    let manifest: serde_json::Value =
        serde_json::from_str(&zip_text(archive_path, "caimeng_manifest.json")).unwrap();
    assert_eq!(manifest["external_reused_entries"], 2);
    assert_eq!(manifest["cfpa_license"], "CC BY-NC-SA 4.0");
    assert_eq!(manifest["cfpa_license_file"], "LICENSE-CFPA.txt");
    assert_eq!(
        manifest["cfpa_contributors"],
        "https://github.com/CFPAOrg/Minecraft-Mod-Language-Package/graphs/contributors"
    );
    assert!(manifest["cfpa_attribution"]
        .as_str()
        .unwrap()
        .contains("CFPA"));
    assert!(manifest["license"]
        .as_str()
        .unwrap()
        .contains("CC BY-NC-SA 4.0"));
    for key in [
        "cfpa_sharealike_notice",
        "cfpa_noncommercial_notice",
        "cfpa_modification_notice",
        "cfpa_warranty_disclaimer",
    ] {
        assert!(!manifest[key].as_str().unwrap().is_empty(), "{key} 不应为空");
    }
    assert!(manifest["cfpa_sharealike_notice"]
        .as_str()
        .unwrap()
        .contains("相同方式共享"));
    assert!(manifest["cfpa_noncommercial_notice"]
        .as_str()
        .unwrap()
        .contains("非商业"));
    assert!(manifest["cfpa_modification_notice"]
        .as_str()
        .unwrap()
        .contains("格式转换"));
    assert_eq!(manifest["credits"].as_str().unwrap().contains("CREDITS.txt"), true);
}

#[test]
fn export_all_merges_every_translated_entry_into_one_versioned_resource_pack() {
    let tmp = TempDir::new("merged");
    let root = tmp.path().join("ColorDreamPack");
    fs::create_dir_all(&root).unwrap();

    // 两个 1.19.2 模组；alpha 自带一份旧 zh_cn 底稿，两个模组都含 shared 命名空间（用于验证同路径合并与冲突提示）
    make_zip(
        &root.join("mods/alpha.jar"),
        &[
            (
                "META-INF/mods.toml",
                "modLoader=\"javafml\"\n[[mods]]\nmodId=\"alpha\"\nversion=\"2.0\"\ndisplayName=\"Alpha Tech\"\n[[dependencies.alpha]]\nmodId=\"minecraft\"\nversionRange=\"[1.19.2,1.19.3)\"\n",
            ),
            (
                "assets/alpha/lang/en_us.json",
                r#"{"item.alpha.sword":"Alpha Sword","item.alpha.draft":"Draft Item","item.alpha.skip":"Skip Me"}"#,
            ),
            (
                "assets/alpha/lang/zh_cn.json",
                r#"{"item.alpha.sword":"阿尔法剑（原译）","item.alpha.legacy":"旧底稿"}"#,
            ),
            (
                "assets/shared/lang/en_us.json",
                r#"{"shared.title":"Shared Title","shared.common":"Common Alpha"}"#,
            ),
        ],
    );
    make_zip(
        &root.join("mods/beta.jar"),
        &[
            (
                "META-INF/mods.toml",
                "modLoader=\"javafml\"\n[[mods]]\nmodId=\"beta\"\nversion=\"1.4\"\ndisplayName=\"Beta Magic\"\n[[dependencies.beta]]\nmodId=\"minecraft\"\nversionRange=\"[1.19.2,1.19.3)\"\n",
            ),
            (
                "assets/beta/lang/en_us.json",
                r#"{"item.beta.gem":"Beta Gem","item.beta.glossary":"Glossary Term"}"#,
            ),
            (
                "assets/shared/lang/en_us.json",
                r#"{"shared.common":"Common Beta"}"#,
            ),
        ],
    );

    let mut result = scan_path(&root, &ScanOptions::default()).unwrap();
    assert_eq!(result.detected_mc_version.as_deref(), Some("1.19.2"));
    assert_eq!(result.packages.len(), 2, "应识别出两个模组内容包");

    // 混合状态：已审核、已修改（未审核草稿）、术语复用、外部复用、跳过；验证「导出全部」包含全部已汉化词条
    let mut skipped_seen = false;
    for pkg in &mut result.packages {
        for unit in &mut pkg.units {
            match unit.key.as_str() {
                "item.alpha.sword" => {
                    unit.target = "阿尔法之剑".to_string();
                    unit.status = TranslationStatus::Approved;
                }
                "item.alpha.draft" => {
                    unit.target = "草稿物品".to_string();
                    unit.status = TranslationStatus::Edited;
                }
                "item.alpha.skip" => {
                    unit.target = String::new();
                    unit.status = TranslationStatus::Skipped;
                    skipped_seen = true;
                }
                "shared.title" => {
                    unit.target = "共享标题".to_string();
                    unit.status = TranslationStatus::GlossaryReused;
                    unit.glossary_reused = true;
                }
                "shared.common" => {
                    unit.target = if unit.source.contains("Alpha") {
                        "通用（Alpha）".to_string()
                    } else {
                        "通用（Beta）".to_string()
                    };
                    unit.status = TranslationStatus::Approved;
                }
                "item.beta.gem" => {
                    unit.target = "贝塔宝石".to_string();
                    unit.status = TranslationStatus::AiDraft;
                }
                "item.beta.glossary" => {
                    unit.target = "术语（外部）".to_string();
                    unit.status = TranslationStatus::ExternalReused;
                    unit.note =
                        "复用自 CFPAOrg/Minecraft-Mod-Language-Package 的 zh_cn".to_string();
                }
                _ => {}
            }
        }
    }
    assert!(skipped_seen, "应存在被跳过的词条用于验证不导出");

    let mut settings = AppSettings::default();
    // 即使开启“仅导出已通过审核的译文”，「导出全部」也必须包含全部已汉化词条（草稿、已修改、复用等）
    settings.export_approved_only = true;

    // ---------- 导出全部：单个整体汉化资源包 ----------
    let out = tmp.path().join("exports-merged");
    let report = exporter::export_merged_pack(&result, &[], &settings, &out).unwrap();

    assert_eq!(report.archives.len(), 1, "导出全部只能生成一个整体资源包");
    let archive = &report.archives[0];
    assert_eq!(archive.mc_version.as_deref(), Some("1.19.2"));
    assert_eq!(archive.merged_packages, 2);
    assert_eq!(report.total_entries, 7, "应导出全部 7 条已汉化词条（跳过未译）");
    assert_eq!(
        fs::read_dir(&out).unwrap().count(),
        1,
        "导出目录只应有一个整体资源包 zip，而不是每个模组一份"
    );
    let file_name = archive
        .path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    assert!(
        file_name.contains("1.19.2"),
        "整体资源包文件名应包含整合包版本: {file_name}"
    );
    assert!(
        file_name.ends_with("-zh_cn.zip"),
        "整体资源包文件名应包含目标语言: {file_name}"
    );

    // pack.mcmeta 按 1.19.2 → pack_format 9
    let meta: serde_json::Value =
        serde_json::from_str(&zip_text(&archive.path, "pack.mcmeta")).unwrap();
    assert_eq!(meta["pack"]["pack_format"], 9);
    assert!(meta["pack"]["description"]
        .as_str()
        .unwrap()
        .contains("1.19.2"));

    // 所有已汉化词条都在同一个 zip 里；已跳过的词条不会出现
    let alpha_lang: serde_json::Value = serde_json::from_str(&zip_text(
        &archive.path,
        "assets/alpha/lang/zh_cn.json",
    ))
    .unwrap();
    assert_eq!(alpha_lang["item.alpha.sword"], "阿尔法之剑");
    assert_eq!(alpha_lang["item.alpha.draft"], "草稿物品");
    assert_eq!(alpha_lang["item.alpha.legacy"], "旧底稿");
    assert!(alpha_lang.get("item.alpha.skip").is_none());

    let beta_lang: serde_json::Value = serde_json::from_str(&zip_text(
        &archive.path,
        "assets/beta/lang/zh_cn.json",
    ))
    .unwrap();
    assert_eq!(beta_lang["item.beta.gem"], "贝塔宝石");
    assert_eq!(beta_lang["item.beta.glossary"], "术语（外部）");

    // 同一命名空间的 zh_cn.json 合并为一份；同名同键冲突保留后扫描到的内容包译文并提示
    let shared_lang: serde_json::Value = serde_json::from_str(&zip_text(
        &archive.path,
        "assets/shared/lang/zh_cn.json",
    ))
    .unwrap();
    assert_eq!(shared_lang["shared.title"], "共享标题");
    let last_shared_target = result
        .packages
        .iter()
        .rev()
        .flat_map(|p| p.units.iter())
        .find(|u| u.key == "shared.common")
        .map(|u| u.target.clone())
        .unwrap();
    assert_eq!(shared_lang["shared.common"], last_shared_target.as_str());
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("1 处") && w.contains("译文冲突")),
        "应提示合并冲突: {:?}",
        report.warnings
    );

    // manifest 记录合并信息、版本与外部复用署名/许可
    let manifest: serde_json::Value = serde_json::from_str(&zip_text(
        &archive.path,
        "caimeng_manifest.json",
    ))
    .unwrap();
    assert_eq!(manifest["merged"], true);
    assert_eq!(manifest["kind"], "整合包整体汉化资源包");
    assert_eq!(manifest["mc_version"], "1.19.2");
    assert_eq!(manifest["pack_format"], 9);
    assert_eq!(manifest["merged_packages"], 2);
    assert_eq!(manifest["entries"], 7);
    let packages = manifest["packages"].as_array().unwrap();
    assert_eq!(packages.len(), 2);
    assert!(packages.iter().any(|p| p.as_str() == Some("Alpha Tech")));
    assert!(packages.iter().any(|p| p.as_str() == Some("Beta Magic")));
    assert_eq!(manifest["external_reused_entries"], 1);
    assert_eq!(manifest["cfpa_license"], "CC BY-NC-SA 4.0");
    assert_eq!(manifest["cfpa_license_file"], "LICENSE-CFPA.txt");
    assert_eq!(
        manifest["cfpa_contributors"],
        "https://github.com/CFPAOrg/Minecraft-Mod-Language-Package/graphs/contributors"
    );
    assert!(manifest["cfpa_attribution"]
        .as_str()
        .unwrap()
        .contains("CFPA"));
    assert!(manifest["license"]
        .as_str()
        .unwrap()
        .contains("CC BY-NC-SA 4.0"));
    for key in [
        "cfpa_sharealike_notice",
        "cfpa_noncommercial_notice",
        "cfpa_modification_notice",
        "cfpa_warranty_disclaimer",
    ] {
        assert!(!manifest[key].as_str().unwrap().is_empty(), "{key} 不应为空");
    }

    let credits = zip_text(&archive.path, "CREDITS.txt");
    assert!(credits.contains("CFPAOrg/Minecraft-Mod-Language-Package"));
    assert!(credits.contains("CC BY-NC-SA 4.0"));
    assert!(credits.contains("https://creativecommons.org/licenses/by-nc-sa/4.0/"));
    assert!(credits.contains("LICENSE-CFPA.txt"));
    assert!(credits.contains("相同方式共享"));
    assert!(credits.contains("非商业性使用"));
    assert!(credits.contains("修改说明"));
    let cfpa_license_text = zip_text(&archive.path, "LICENSE-CFPA.txt");
    assert!(cfpa_license_text.contains("Attribution-NonCommercial-ShareAlike 4.0 International"));

    // 即使扫描结果没有整体版本，也能从内容包元数据推断出 1.19.2
    let mut no_detected = result.clone();
    no_detected.detected_mc_version = None;
    let out_fallback = tmp.path().join("exports-fallback");
    let fallback =
        exporter::export_merged_pack(&no_detected, &[], &settings, &out_fallback).unwrap();
    assert_eq!(fallback.archives.len(), 1);
    assert_eq!(fallback.archives[0].mc_version.as_deref(), Some("1.19.2"));
    let meta_fallback: serde_json::Value = serde_json::from_str(&zip_text(
        &fallback.archives[0].path,
        "pack.mcmeta",
    ))
    .unwrap();
    assert_eq!(meta_fallback["pack"]["pack_format"], 9);

    // ---------- 导出当前包：保留原有单包导出行为，并继续遵守“仅已审核”设置 ----------
    let out_single = tmp.path().join("exports-single");
    let single = exporter::export_packages(&result, &[], &settings, &out_single).unwrap();
    assert_eq!(single.archives.len(), 2, "单包导出仍为每个内容包一份资源包");
    for archive in &single.archives {
        assert!(archive.mc_version.is_none());
        assert_eq!(archive.merged_packages, 0);
    }
    assert_eq!(
        single.total_entries, 3,
        "单包导出在“仅已审核”设置下只包含 3 条已审核译文"
    );
    assert_eq!(fs::read_dir(&out_single).unwrap().count(), 2);
}
