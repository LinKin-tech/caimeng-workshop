# 彩梦汉化工坊 · Caimeng Workshop

**Minecraft 整合包汉化工作台 · v1.3.1**

彩梦汉化工坊是一款使用 **Rust** 编写的跨平台桌面应用（Windows / Linux），面向 Minecraft 整合包汉化场景：从扫描、术语复用、AI 翻译、人工审核，到任务书写回与汉化资源包导出，一站式完成整个汉化流程。界面为完全原创设计，内置 6 套可实时切换的主题风格。

> 当前状态：v1.3.1 已完成 CFPA 许可合规补强、构建与发布；源码托管于 [GitHub 仓库](https://github.com/LinKin-tech/caimeng-workshop)。

---

## 目录

- [核心功能](#核心功能)
- [支持的内容与版本](#支持的内容与版本)
- [AI 接入](#ai-接入)
- [术语库与 CSV 导入](#术语库与-csv-导入)
- [外部汉化资源包复用](#外部汉化资源包复用)
- [AI Skills](#ai-skills)
- [任务书写回与备份](#任务书写回与备份)
- [汉化资源包导出](#汉化资源包导出)
- [运行与数据目录](#运行与数据目录)
- [从源码构建](#从源码构建)
- [测试](#测试)
- [项目结构](#项目结构)
- [已知限制](#已知限制)
- [许可与声明](#许可与声明)

---

## 核心功能

| 模块 | 说明 |
| --- | --- |
| 整合包扫描 | 递归识别整合包中的模组 jar、资源包、光影包、服务端插件、任务书（FTB Quests / Better Questing）与 KubeJS 脚本，自动提取可翻译文本并识别加载器与 MC 版本 |
| 翻译工作台 | 以内容包 → 文本单元的两级结构管理译文，支持筛选、搜索、逐条编辑、状态流转（待翻译 / 术语复用 / AI 草稿 / 已修改 / 已审核 / 已跳过）与批量操作 |
| 术语复用 | 翻译前自动对比术语库，命中术语直接复用，无需消耗 AI 额度；术语也可随提示词一起提供给 AI 作为强制参考 |
| 外部汉化复用 | 导入 CFPA 等开源汉化资源包或本地资源包（ZIP / 已解压目录），扫描时按「命名空间 + 语言键」直接复用已有译文，命中内容不提交给 AI；支持一键获取 CFPA 最新 Release |
| AI 翻译 | 批量请求、JSON 结构校验、占位符（`%s`、`%1$s`、`{0}` 等）完整性检查、失败自动重试一次；AI 返回的草稿进入“AI 草稿”状态等待人工审核 |
| AI 模型列表 | 在「AI 与设置」中一键获取当前平台可用模型并下拉选择，无需逐项手动配置模型名称；获取失败时仍可手动填写 |
| 人工审核 | 审核通过的译文可一键写入术语库；每次审核操作都会记录到本地 SQLite 的审核历史表 |
| 任务书写回 | 生成写回计划 → 弹窗向用户确认 → 自动备份原文件 → 校验结构后写回原文件；若文件在扫描后被外部修改则自动中止，不会破坏原文件 |
| 汉化资源包导出 | 「导出全部」把整合包内所有已汉化词条合并为**单个**整体汉化资源包 zip，文件名与 `pack.mcmeta` 的 `pack_format` 按当前整合包 Minecraft 版本生成（如 1.19.2 → 9），不再每个模组各导出一份；「导出当前包」仍可按单个内容包导出；自动合并已有 `zh_cn` 底稿，含外部复用译文时附带 `CREDITS.txt`，含 CFPA 译文时另附 `LICENSE-CFPA.txt` 完整许可全文 |
| 术语库 | 本地 SQLite 存储，位于程序运行目录下的 `caimeng_data/glossary.sqlite3`；支持增删改查、审核状态、分类、来源与备注；术语库页面提供**分类下拉框**按分类筛选，不再把分类标签堆在一起 |
| CSV 术语导入 | 从 CSV 术语表批量导入术语：自动识别逗号 / 分号 / Tab 分隔符与表头，支持 RFC 4180 引号转义、UTF-8 / UTF-16 / GB18030 编码，导入前可预览解析结果并查看跳过行数与警告 |
| 自定义提示词 | 7 类内容各自拥有可编辑的译者提示词，可随时恢复默认；系统级保留规则与术语强制约束始终生效 |
| AI Skills | 内置 6 个可修改的技能文件，支持导入外部 Markdown / TXT / JSON 技能、新建自定义技能、启用/停用与重置内置技能 |
| 主题切换 | 6 套原创主题（星云紫境、雾松青岚、琥珀余晖、深海秘境、樱霞绯语、石墨极简），设置页实时切换并持久化 |
| 本地路径选择器 | 自研路径选择器，无需依赖系统文件对话框即可选择整合包目录、CSV 与技能文件 |

## 支持的内容与版本

- **Minecraft 版本**：覆盖 1.12.2 至最新版本（内置 1.12.2、1.16.5、1.18.2、1.19.x、1.20.x、1.21.x 等预设，并支持自动检测；未知版本可手动指定，导出资源包时自动换算 `pack_format`）。
- **内容类型**（7 类）：
  - 模组（Forge / NeoForge / Fabric / Quilt，现代 JSON 语言文件与 1.12.2 旧版 `.lang` 均支持）
  - 资源包（zip / 目录）
  - 光影包（`shaders/lang/*.lang`）
  - 任务书（FTB Quests `.snbt` 与 Better Questing 任务文件）
  - KubeJS 脚本（`server_scripts` / `client_scripts` / `startup_scripts` 中的玩家可见字符串）
  - 服务端插件
  - 其他文本（纯文本、YAML 等）
- **文本格式**：JSON、1.12 `.lang`、SNBT、JavaScript 字符串、YAML、纯文本；扫描时记录每个文本单元在源文件中的字节区间，用于安全写回。

## AI 接入

内置 12 个平台预设，统一支持 **OpenAI 兼容 / Anthropic / Gemini** 三种协议：

| 类别 | 平台 |
| --- | --- |
| 云端 | OpenAI、DeepSeek、Moonshot Kimi、智谱 GLM、通义千问 DashScope、硅基流动、Anthropic Claude、Google Gemini |
| 本地部署 | Ollama（默认 `http://127.0.0.1:11434/v1`）、LM Studio（`http://127.0.0.1:1234/v1`）、llama.cpp（`http://127.0.0.1:8080/v1`） |
| 自定义 | 任意 OpenAI / Anthropic / Gemini 兼容代理或自建网关 |

- 每个平台分别保存 Base URL、API Key、模型名、协议、温度、超时与最大输出长度；本地模型无需 API Key。
- **获取模型列表**：填写 API 地址与 API Key 后点击「获取模型列表」，程序会按当前协议请求平台模型接口（OpenAI 兼容 `/models`、Anthropic `/v1/models`、Gemini `/v1beta/models`），解析后在下拉框中选择即可，无需逐项手动配置；也可以继续手动填写模型名称。
- 设置页提供“测试连接”按钮，验证地址、密钥与模型是否可用；可先获取模型列表再测试连接。
- 翻译请求按批发送（批大小可配置），返回结果会校验 ID、空译文与格式占位符，未通过校验时自动携带修正提示重试一次。

## 术语库与 CSV 导入

- 术语存储在运行目录下的 SQLite 数据库 `caimeng_data/glossary.sqlite3`（WAL 模式），支持按原文、译文、备注、分类模糊搜索（不区分大小写）。
- 同一组 `(原文, 译文)` 唯一；重复导入时自动更新分类、备注与审核状态。
- **翻译前复用**：开始翻译或应用术语时，仅使用“已审核”的术语条目直接填充译文，状态标记为“术语复用”。
- **审核入术语库**：人工审核通过后的译文可选择写入术语库，并记录审核历史（旧译文、新译文、操作类型、时间）。
- **分类下拉筛选**（v1.2）：术语库页面使用下拉框选择「全部分类」或某个分类（附带条目计数），分类数量再多也不会挤在一起；分类筛选可与搜索、仅看已批准叠加使用。
- **CSV 导入**：术语表文件使用 **CSV** 格式（v1.0 文档中误写为 SVG，v1.1 已更正）：
  1. 表头支持 `source,target` 或 `原文,译文`，可选列为 `category,note,approved`（分类、备注、已审核）；未检测到表头时按列顺序读取：原文、译文、分类、备注、已审核；
  2. 自动识别逗号 `,`、分号 `;` 与 Tab 三种分隔符，支持 RFC 4180 引号转义、引号内逗号与换行、`#` 注释行与空行；
  3. 编码支持 UTF-8（含 BOM）、UTF-16（含 BOM）与中文 Excel 常见的 GBK / GB18030；
  4. 导入前可预览解析结果、跳过行数与警告，确认后一次性写入 SQLite；重复的 `(原文, 译文)` 会自动更新。

## 外部汉化资源包复用

v1.2 新增：把开源汉化资源包的成果直接复用到整合包汉化中，避免重复调用 AI。

- **参考项目**：[CFPAOrg/Minecraft-Mod-Language-Package](https://github.com/CFPAOrg/Minecraft-Mod-Language-Package)（Minecraft 模组汉化万用包），遵循 **CC BY-NC-SA 4.0**；[贡献者名单](https://github.com/CFPAOrg/Minecraft-Mod-Language-Package/graphs/contributors) 与 [许可全文](https://creativecommons.org/licenses/by-nc-sa/4.0/) 一并保留。
- **两种导入方式**：
  1. **导入本地资源包 / 目录**：选择资源包 `.zip`，或已解压的资源包目录 / CFPA 仓库目录；
  2. **从 CFPA 获取最新资源包**：程序通过 GitHub API 读取 CFPA 最新 Release，列出可选资源包（按当前设置的 Minecraft 版本自动预选），确认后下载并导入；也可在弹窗中手动切换其它版本 / 加载器的资源包。
- **匹配规则**：以「命名空间 + 语言键」（如 `assets/<namespace>/lang/zh_cn.json` 中的 `example` + `item.example.wand`）为唯一键；若外部资源包同时提供原文（`en_us`），还会校验原文一致后才复用，避免错配。
- **直接复用、不提交 AI**：命中的条目在扫描结束时就填入译文，状态标记为「外部复用」，因此不会进入 AI 翻译批次；未命中的条目照常交给 AI 或人工翻译。
- **不覆盖已有译文**：只填充原本没有译文的条目，已有术语复用或人工译文保持不变。
- **索引持久化**：导入的资源包与词条索引保存在 SQLite 的 `external_packs` / `external_entries` 表中；支持在页面上查看已导入资源包、再次导入覆盖更新，或一键清除外部索引。
- **导出署名与许可**：导出的汉化资源包（单包或合并整体包）若包含外部复用译文，会在 zip 内附带 `CREDITS.txt`，完整列出署名、项目地址、贡献者页面、许可链接、修改说明、非商业与相同方式共享要求；若包含 CFPA 译文，还会附带 `LICENSE-CFPA.txt`（CC BY-NC-SA 4.0 完整协议全文）。`caimeng_manifest.json` 同步记录 `credits` / `license` / `cfpa_attribution` / `cfpa_contributors` / `cfpa_license_file` / `cfpa_sharealike_notice` / `cfpa_noncommercial_notice` / `cfpa_modification_notice` / `cfpa_warranty_disclaimer` 等字段。
- **致谢**：程序页脚、术语库页面与关于页均展示 CFPA 开源致谢；感谢 CFPAOrg 及全体贡献者、译者的无私奉献。本项目与 CFPAOrg 无隶属关系。

> 本地导入的外部资源包请遵循其随附的许可证与署名要求；复用内容的版权归原作者与译者所有。

## AI Skills

- 内置 6 个技能（位于 `caimeng_data/skills/`）：模组设定考据、资源包风格统一、术语库整理、KubeJS 安全翻译、任务书叙事流畅、光影选项术语。
- 内置技能与自定义技能都是可读的 Markdown 文件（带 front matter），可以直接在应用内修改内容、名称、描述、分类与启用状态，也可以重置为内置默认值。
- 支持导入外部 `.md` / `.txt` / `.json` 技能文件；导入时自动避免 ID 冲突。
- 翻译时只注入“已启用且分类匹配（或通用分类）”的技能内容。

## 任务书写回与备份

任务书（FTB Quests / Better Questing）、KubeJS 脚本等**磁盘上的文本文件**支持原位写回：

1. 点击“写回任务书”后先生成**写回计划**（只读，不改动任何文件）；
2. 弹窗列出将要修改的文件、条目数量与差异，由用户明确确认；
3. 确认后，程序先把每个原文件复制到 `caimeng_data/backups/writeback-<时间戳>/` 并生成清单 `manifest.json`；
4. 执行前再次比对文件内容哈希，若文件在扫描后被外部修改则中止写回，原文件与备份均不受影响；
5. 写回后对 JSON / SNBT 等结构进行校验；如校验失败会自动还原。

压缩包内的模组语言文件不支持原位写回（不会修改 jar），请使用“导出汉化资源包”。

## 汉化资源包导出

> **v1.3 更新**：「导出全部」不再为每个模组各生成一份资源包，而是把整合包内**所有已汉化词条**合并成**一个**对应当前整合包版本的汉化资源包 zip。
>
> **v1.3.1 许可合规补强**：含 CFPA 译文的导出包新增完整 `LICENSE-CFPA.txt`、贡献者链接、修改说明、非商业与相同方式共享声明；单包导出与合并整体导出同步生效。

- **导出全部（整体汉化资源包）**：
  - 把整合包内所有可导出的内容包（模组、资源包、光影包等）的已汉化语言词条合并进同一个 zip；例如当前整合包为 Minecraft 1.19.2，就只生成一个 `pack_format = 9` 的整体资源包，而不是每个模组一份。
  - 文件名形如 `{整合包名}-{Minecraft 版本}-{目标语言}.zip`（如 `ColorDreamPack-1.19.2-zh_cn.zip`）。
  - `pack.mcmeta` 的 `pack_format` 按整合包 Minecraft 版本换算（1.19.2 → 9、1.20.1 → 15、1.21.1 → 34 等）；版本推断顺序为：扫描检测到的整合包版本 → 内容包元数据中最常见的版本 → 设置页手动指定的版本 → 默认 `1.20.1`。
  - 包含**全部已汉化词条**（AI 草稿、已修改、术语复用、外部复用、已审核），仅排除未翻译与已跳过的条目；设置里的“导出当前包时只包含已通过审核的译文”只影响「导出当前包」。
  - 按目标语言文件路径（`assets/<namespace>/lang/<lang>.*`）合并：同一命名空间的语言文件合并为一份；多个模组对「同一语言文件同一键」给出不同译文时，保留后扫描到的内容包译文，并在导出报告中提示冲突数量。
  - 源内容包中已有的目标语言译文会作为底稿保留，扫描到的译文优先覆盖。
  - `caimeng_manifest.json` 记录 `merged: true`、`kind`、`mc_version`、`pack_format`、`merged_packages`、`packages`、`language_files` 等合并信息。
- **导出当前包（单个内容包）**：仍按单个内容包导出独立 zip（每个内容包一份），并继续遵守“仅导出已通过审核的译文”设置。
- 任务书、KubeJS 脚本等没有语言文件路径的文本不会进入资源包，请使用「写回原文件」。
- 导出报告会列出整体资源包（或每个单包）的文件名、Minecraft 版本、合并内容包数、条目数与警告信息。
- 若导出内容包含「外部复用」译文，zip 内会附带 `CREDITS.txt`；含 CFPA 译文时另附 `LICENSE-CFPA.txt` 完整协议全文。`caimeng_manifest.json` 同步记录 `external_reused_entries`、`license` 及 CFPA 署名、贡献者页面、修改说明、非商业与相同方式共享声明（合并后的整体资源包同样保留）。复用自 CFPA 的译文及其合并、整理、格式转换形成的改编部分按 CC BY-NC-SA 4.0 提供；如整体构成改编，则整体适用同一许可。

## 运行与数据目录

- **Windows**：双击 `CaimengWorkshop-v1.3.1-windows-x86_64.exe` 即可运行。
- **Linux**：`chmod +x caimeng-workshop-v1.3.1-linux-x86_64 && ./caimeng-workshop-v1.3.1-linux-x86_64`（需要 X11 或 Wayland 桌面环境及 OpenGL 支持）。

所有数据均保存在**程序运行目录**下的 `caimeng_data/` 中（可通过环境变量 `CAIMENG_DATA_DIR` 覆盖）：

```
caimeng_data/
├── glossary.sqlite3        # 术语库、设置、审核历史、外部资源包索引（SQLite）
├── external_packs/         # 从 CFPA 最新 Release 下载的资源包 zip 存档
├── skills/                 # 内置与自定义 AI Skills（Markdown）
├── backups/                # 任务书写回前的原文件备份与 manifest.json
├── exports/                # 导出的汉化资源包 zip
└── logs/                   # 预留日志目录
```

## 从源码构建

开发与构建环境为 **WSL Ubuntu 26.04**，未在 Windows 上安装任何软件。

```bash
# 1. 安装 Rust 工具链（rustup）与 Windows 交叉编译目标
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
source "$HOME/.cargo/env"
rustup target add x86_64-pc-windows-gnu

# 2. 交叉编译所需工具（mingw-w64）与 Linux 图形库
sudo apt-get install -y gcc-mingw-w64-x86-64 pkg-config libx11-dev libxcb1-dev \
    libxkbcommon-dev libgl1-mesa-dev libwayland-dev libxrandr-dev libxi-dev libxcursor-dev

# 3. 构建 Linux 版本
cargo build --release
# 产物：target/release/caimeng-workshop

# 4. 交叉编译 Windows 版本
export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc
export AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar
cargo build --release --target x86_64-pc-windows-gnu
# 产物：target/x86_64-pc-windows-gnu/release/caimeng-workshop.exe
```

说明：

- 字体 `assets/fonts/NotoSansCJKsc-Regular.otf` 与图标 `assets/icon.ico` / `assets/icon.png` 通过 `include_bytes!` 与 `build.rs` 内嵌到可执行文件中，运行时无需额外资源文件。
- Windows 版本在交叉编译时由 `winres` 调用 `x86_64-w64-mingw32-windres` 写入图标与版本信息。
- 在 WSL 中交叉编译 Windows 版本时，`build.rs` 会自动查找并调用 `x86_64-w64-mingw32-windres` / `x86_64-w64-mingw32-ar`（也可用 `WINDRES` / `AR` 环境变量覆盖），并把图标与版本资源直接链接进 `.rsrc` 节。
- `[profile.release]` 已开启 LTO、单代码生成单元与符号剥离，以减小体积并提升运行性能。

## 测试

```bash
cargo check --all-targets
cargo test
```

当前共 **45 个测试**（39 个单元测试 + 6 个端到端集成测试），全部通过、0 警告。

测试覆盖：术语库增删改查与持久化、CSV 解析（表头识别、分隔符自动识别、引号转义、编码与警告）、AI 模型列表 URL 与响应解析、内置/自定义 Skills 的修改与重置、AI 请求体与响应解析、占位符校验、JSON / SNBT / JS 文本扫描、模组 jar 与整合包扫描、任务书写回与备份、文件变更中止、整体汉化资源包合并导出（版本换算、同命名空间合并、冲突提示、署名保留）与单包导出、主题与版本兼容性、外部资源包解析与复用、命中条目跳过 AI、导出署名与许可等。

## 项目结构

```
.
├── Cargo.toml / Cargo.lock
├── build.rs                    # Windows 资源（图标、版本信息）
├── assets/                     # 内嵌字体、图标与第三方许可全文（licenses/）
├── src/
│   ├── main.rs                 # 桌面应用入口（eframe）
│   ├── lib.rs                  # 核心模块导出
│   ├── model.rs                # 数据模型、内容类型、AI 平台、设置
│   ├── prompts.rs              # 默认提示词与 6 个内置 Skill
│   ├── db.rs                   # SQLite 术语库 / 设置 / 审核历史
│   ├── csv_import.rs           # CSV 术语表解析
│   ├── external_pack.rs        # 外部汉化资源包解析、CFPA Release 获取与复用
│   ├── skills.rs               # Skill 读写、导入、重置
│   ├── text_scan.rs            # JSON / SNBT / JS 字符串扫描与区间定位
│   ├── scanner.rs              # 整合包 / jar / zip / 任务书 / KubeJS 扫描
│   ├── ai.rs                   # 三种协议请求、提示词构建、响应校验与重试
│   ├── writer.rs               # 写回计划、备份、校验与执行
│   ├── exporter.rs             # 汉化资源包导出
│   ├── themes.rs               # 6 套主题配色与原创纹样
│   ├── util.rs                 # 哈希、占位符、编码、pack_format 换算
│   └── ui/                     # 自绘界面：主题、控件、路径选择器、7 个页面与弹窗
├── tests/                      # 端到端集成测试
└── LICENSE
```

## 已知限制

- 压缩包（jar / zip）内的语言文件不会被原位修改，请使用“导出汉化资源包”。
- KubeJS 等脚本仅翻译静态字符串字面量，不会执行或理解脚本逻辑；涉及拼接、变量插值的文本会被跳过。
- AI 译文质量取决于所选模型，正式发布前请务必人工审核。
- 图形界面需要可用的 OpenGL 环境；无显示服务器的纯命令行环境无法运行桌面窗口。
- 当前 v1.3.1 的 Linux 可执行文件为 x86_64 构建；其他架构需自行交叉编译。
- 外部资源包复用基于「命名空间 + 语言键」匹配（提供原文时额外校验原文一致）；外部包中不存在的词条仍需交由 AI 或人工翻译。
- 外部资源包内容版权归原作者与译者所有。复用自 CFPA 的内容及其改编部分按 CC BY-NC-SA 4.0 提供（如整体构成改编则整体适用），再分发时须保留署名、注明修改、非商业使用并相同方式共享；本地导入的非 CFPA 资源包请遵循各自原许可。

## 许可与声明

- 本项目以 [MIT License](LICENSE) 开源。
- **开源致谢与 CFPA 许可**：外部汉化复用功能参考并支持 [CFPAOrg/Minecraft-Mod-Language-Package](https://github.com/CFPAOrg/Minecraft-Mod-Language-Package)（Minecraft 模组汉化万用包）。感谢 CFPAOrg 及全体贡献者、译者的奉献；本项目与 CFPAOrg 无隶属关系。
  - 复用自 CFPA 的译文，以及对其筛选、按命名空间与语言键合并、格式转换形成的改编部分，按 [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/) 提供；如导出的资源包整体构成改编，则整体亦按同一许可提供。复用译文文本未由本程序 AI 改写。
  - 该许可要求**署名、注明修改、非商业性使用与相同方式共享**；不得附加法律条款或技术措施限制他人行使许可权利。
  - 含 CFPA 译文的导出资源包会附带 `CREDITS.txt` 与 `LICENSE-CFPA.txt` 完整协议全文，并在 `caimeng_manifest.json` 中记录对应署名与许可元数据。
  - 贡献者页面：<https://github.com/CFPAOrg/Minecraft-Mod-Language-Package/graphs/contributors>；许可原文：<https://github.com/CFPAOrg/Minecraft-Mod-Language-Package/blob/main/LICENSE>。
- 本工具仅用于学习、交流与个人汉化用途。汉化并分发他人作品前，请遵守原模组 / 整合包作者的知识产权与许可协议。
- 使用云端 AI 平台时，待翻译文本会发送至对应平台，请自行评估隐私与合规要求；敏感内容请使用本地模型。
