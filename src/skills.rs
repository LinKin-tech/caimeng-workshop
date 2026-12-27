use crate::model::{ContentKind, Skill};
use crate::prompts::BUILTIN_SKILLS;
use anyhow::{anyhow, Context, Result};
use chrono::Local;
use std::fs;
use std::path::{Path, PathBuf};

pub struct SkillStore {
    dir: PathBuf,
    skills: Vec<Skill>,
}

impl SkillStore {
    pub fn load_or_init(data_dir: &Path) -> Result<Self> {
        let dir = data_dir.join("skills");
        fs::create_dir_all(&dir).with_context(|| format!("无法创建技能目录 {}", dir.display()))?;
        for def in BUILTIN_SKILLS {
            let path = dir.join(format!("{}.md", def.id));
            if !path.exists() {
                let skill = Skill {
                    id: def.id.to_string(),
                    name: def.name.to_string(),
                    description: def.description.to_string(),
                    category: def.category,
                    content: def.content.to_string(),
                    built_in: true,
                    enabled: true,
                    path: path.to_string_lossy().to_string(),
                };
                write_skill_file(&path, &skill)?;
            }
        }
        let mut store = Self {
            dir,
            skills: Vec::new(),
        };
        store.reload()?;
        Ok(store)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn reload(&mut self) -> Result<()> {
        let mut skills = Vec::new();
        for entry in fs::read_dir(&self.dir)
            .with_context(|| format!("无法读取技能目录 {}", self.dir.display()))?
        {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(ext.as_str(), "md" | "skill" | "txt" | "json") {
                continue;
            }
            match read_skill_file(&path) {
                Ok(mut skill) => {
                    if skill.id.trim().is_empty() {
                        skill.id = sanitize_id(
                            path.file_stem().and_then(|s| s.to_str()).unwrap_or("skill"),
                        );
                    }
                    skill.path = path.to_string_lossy().to_string();
                    skills.push(skill);
                }
                Err(err) => eprintln!("跳过无法解析的技能 {}: {err}", path.display()),
            }
        }
        skills.sort_by(|a, b| {
            b.built_in
                .cmp(&a.built_in)
                .then(a.category.cmp(&b.category))
                .then(a.name.cmp(&b.name))
        });
        self.skills = skills;
        Ok(())
    }

    pub fn skills(&self) -> &[Skill] {
        &self.skills
    }

    pub fn skills_mut(&mut self) -> &mut [Skill] {
        &mut self.skills
    }

    pub fn get(&self, id: &str) -> Option<&Skill> {
        self.skills.iter().find(|s| s.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Skill> {
        self.skills.iter_mut().find(|s| s.id == id)
    }

    pub fn apply_enabled(&mut self, enabled_ids: &[String]) {
        for skill in &mut self.skills {
            skill.enabled = enabled_ids.iter().any(|id| id == &skill.id);
        }
    }

    pub fn enabled_ids(&self) -> Vec<String> {
        self.skills
            .iter()
            .filter(|s| s.enabled)
            .map(|s| s.id.clone())
            .collect()
    }

    pub fn save(&mut self, skill: &mut Skill) -> Result<()> {
        if skill.id.trim().is_empty() {
            skill.id = format!("custom-{}", Local::now().timestamp());
        }
        if skill.path.is_empty() {
            let path = self.dir.join(format!("{}.md", sanitize_id(&skill.id)));
            skill.path = path.to_string_lossy().to_string();
        }
        write_skill_file(Path::new(&skill.path), skill)?;
        if let Some(existing) = self.skills.iter_mut().find(|s| s.id == skill.id) {
            *existing = skill.clone();
        } else {
            self.skills.push(skill.clone());
        }
        Ok(())
    }

    pub fn create_custom(&mut self, name: &str, category: ContentKind) -> Result<Skill> {
        let stamp = Local::now().timestamp_millis();
        let id = format!("custom-{stamp}");
        let path = self.dir.join(format!("{id}.md"));
        let mut skill = Skill {
            id,
            name: if name.trim().is_empty() {
                "未命名技能".to_string()
            } else {
                name.trim().to_string()
            },
            description: "自定义本地化技能，可在右侧编辑后保存。".to_string(),
            category,
            content: "请在这里描述该技能希望 AI 遵循的翻译规则、术语偏好与输出要求。".to_string(),
            built_in: false,
            enabled: true,
            path: path.to_string_lossy().to_string(),
        };
        self.save(&mut skill)?;
        Ok(skill)
    }

    pub fn delete_custom(&mut self, id: &str) -> Result<()> {
        let Some(skill) = self.skills.iter().find(|s| s.id == id).cloned() else {
            return Ok(());
        };
        if skill.built_in {
            return Err(anyhow!("内置技能不可删除，但可以重置或关闭"));
        }
        let path = PathBuf::from(&skill.path);
        if path.exists() {
            fs::remove_file(&path).with_context(|| format!("无法删除 {}", path.display()))?;
        }
        self.skills.retain(|s| s.id != id);
        Ok(())
    }

    pub fn reset_builtin(&mut self, id: &str) -> Result<()> {
        let def = BUILTIN_SKILLS
            .iter()
            .find(|d| d.id == id)
            .ok_or_else(|| anyhow!("未找到内置技能 {id}"))?;
        let path = self.dir.join(format!("{}.md", def.id));
        let skill = Skill {
            id: def.id.to_string(),
            name: def.name.to_string(),
            description: def.description.to_string(),
            category: def.category,
            content: def.content.to_string(),
            built_in: true,
            enabled: true,
            path: path.to_string_lossy().to_string(),
        };
        write_skill_file(&path, &skill)?;
        if let Some(existing) = self.skills.iter_mut().find(|s| s.id == id) {
            *existing = skill;
        }
        Ok(())
    }

    pub fn import_file(&mut self, source: &Path) -> Result<Skill> {
        let raw = fs::read_to_string(source)
            .with_context(|| format!("无法读取技能文件 {}", source.display()))?;
        let mut skill = parse_skill_text(&raw, source)?;
        let base = sanitize_id(&skill.id);
        let mut id = base.clone();
        let mut n = 2;
        while self.skills.iter().any(|s| s.id == id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        skill.id = id.clone();
        skill.built_in = false;
        skill.enabled = true;
        let path = self.dir.join(format!("{id}.md"));
        skill.path = path.to_string_lossy().to_string();
        write_skill_file(&path, &skill)?;
        self.skills.push(skill.clone());
        Ok(skill)
    }

    pub fn relevant_enabled(&self, kind: ContentKind) -> Vec<Skill> {
        self.skills
            .iter()
            .filter(|s| s.enabled && (s.category == kind || s.category == ContentKind::Other))
            .cloned()
            .collect()
    }
}

fn write_skill_file(path: &Path, skill: &Skill) -> Result<()> {
    let text = format!(
        "---\nid: {}\nname: {}\ndescription: {}\ncategory: {}\nbuilt_in: {}\nenabled: {}\n---\n{}",
        one_line(&skill.id),
        one_line(&skill.name),
        one_line(&skill.description),
        skill.category.prompt_key(),
        skill.built_in,
        skill.enabled,
        skill.content.trim()
    );
    fs::write(path, text).with_context(|| format!("无法写入技能文件 {}", path.display()))?;
    Ok(())
}

fn read_skill_file(path: &Path) -> Result<Skill> {
    let raw =
        fs::read_to_string(path).with_context(|| format!("无法读取技能文件 {}", path.display()))?;
    let mut skill = parse_skill_text(&raw, path)?;
    skill.path = path.to_string_lossy().to_string();
    Ok(skill)
}

fn parse_skill_text(raw: &str, path: &Path) -> Result<Skill> {
    let trimmed = raw.trim_start_matches('\u{feff}');
    if trimmed.trim_start().starts_with('{') {
        let mut skill: Skill = serde_json::from_str(trimmed).context("技能 JSON 格式不正确")?;
        skill.path = path.to_string_lossy().to_string();
        return Ok(skill);
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("imported-skill");
    if let Some((meta, body)) = split_frontmatter(trimmed) {
        let mut id = String::new();
        let mut name = String::new();
        let mut description = String::new();
        let mut category = ContentKind::Other;
        let mut built_in = false;
        let mut enabled = true;
        for line in meta.lines() {
            let Some((k, v)) = line.split_once(':') else {
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            let value = v.trim().to_string();
            match key.as_str() {
                "id" => id = value,
                "name" => name = value,
                "description" => description = value,
                "category" => {
                    category = ContentKind::from_prompt_key(&value).unwrap_or(ContentKind::Other)
                }
                "built_in" => built_in = value.eq_ignore_ascii_case("true"),
                "enabled" => enabled = value.eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
        if name.is_empty() {
            name = title_from_markdown(body).unwrap_or_else(|| stem.to_string());
        }
        return Ok(Skill {
            id: if id.is_empty() { sanitize_id(stem) } else { id },
            name,
            description,
            category,
            content: body.trim().to_string(),
            built_in,
            enabled,
            path: path.to_string_lossy().to_string(),
        });
    }

    // 普通 Markdown / TXT skill：整份文件就是提示词。
    let title = title_from_markdown(trimmed).unwrap_or_else(|| stem.to_string());
    let description = trimmed
        .lines()
        .skip_while(|l| l.trim().is_empty() || l.trim_start().starts_with('#'))
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim().chars().take(72).collect::<String>())
        .unwrap_or_else(|| "从文件导入的自定义技能".to_string());
    Ok(Skill {
        id: sanitize_id(stem),
        name: title,
        description,
        category: ContentKind::Other,
        content: trimmed.trim().to_string(),
        built_in: false,
        enabled: true,
        path: path.to_string_lossy().to_string(),
    })
}

fn split_frontmatter(raw: &str) -> Option<(&str, &str)> {
    let rest = raw.strip_prefix("---")?;
    let rest = rest
        .strip_prefix("\r\n")
        .or_else(|| rest.strip_prefix('\n'))?;
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        if line.trim() == "---" {
            let meta = &rest[..offset];
            let body = &rest[offset + line.len()..];
            return Some((meta, body));
        }
        offset += line.len();
    }
    None
}

fn title_from_markdown(text: &str) -> Option<String> {
    text.lines()
        .map(|l| l.trim())
        .find(|l| l.starts_with("# "))
        .map(|l| l.trim_start_matches('#').trim().to_string())
}

fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ").trim().to_string()
}

fn sanitize_id(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if c == '-' || c == '_' || c.is_whitespace() {
            if !out.ends_with('-') {
                out.push('-');
            }
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        format!("skill-{}", Local::now().timestamp())
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "caimeng-skill-test-{}-{}-{}",
            name,
            std::process::id(),
            Local::now().timestamp_nanos_opt().unwrap_or_default()
        ))
    }

    #[test]
    fn creates_and_edits_builtin_skills() {
        let dir = temp_dir("builtin");
        let mut store = SkillStore::load_or_init(&dir).unwrap();
        assert!(store.skills().len() >= 6);
        let mut skill = store.get("mod-lore").unwrap().clone();
        assert!(skill.built_in);
        skill.content = "自定义修改后的规则".into();
        store.save(&mut skill).unwrap();
        let reloaded = SkillStore::load_or_init(&dir).unwrap();
        assert_eq!(
            reloaded.get("mod-lore").unwrap().content,
            "自定义修改后的规则"
        );
        store.reset_builtin("mod-lore").unwrap();
        assert!(store
            .get("mod-lore")
            .unwrap()
            .content
            .contains("Minecraft 模组文本"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn imports_markdown_as_custom_skill() {
        let dir = temp_dir("import");
        let file = dir.join("source").join("quest-polish.md");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(
            &file,
            "# 任务书润色\n\n让任务标题更短。\n\n- 标题不超过 10 字",
        )
        .unwrap();
        let mut store = SkillStore::load_or_init(&dir).unwrap();
        let skill = store.import_file(&file).unwrap();
        assert!(!skill.built_in);
        assert_eq!(skill.name, "任务书润色");
        assert!(skill.content.contains("标题不超过"));
        let _ = fs::remove_dir_all(&dir);
    }
}
