// 工程域 · schema：由 ensure_schema 统一执行的建表 SQL（幂等）。自单文件
// project.rs 按主题拆出（2026-12-14，守卫规则 31）；纯 SQL 常量，无共享
// 助手引用。
/// 工程域 schema：由 ensure_schema 统一执行（幂等），与主库 batch 分离
/// 保持本域自成一体；新表同时登记进 MIGRATED_BUSINESS_TABLES，否则
/// 整库存储迁移（换存储目录）会漏搬工程数据。
pub(crate) const PROJECT_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS project_shows (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS project_episodes (
    id TEXT PRIMARY KEY,
    show_id TEXT NOT NULL,
    number INTEGER NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'none',
    script_path TEXT NOT NULL DEFAULT '',
    sort_order REAL NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    output_asset_id TEXT,
    FOREIGN KEY (show_id) REFERENCES project_shows(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_project_episodes_show ON project_episodes(show_id);

CREATE TABLE IF NOT EXISTS project_characters (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    role_tag TEXT NOT NULL DEFAULT '',
    bio TEXT NOT NULL DEFAULT '',
    prompt TEXT NOT NULL DEFAULT '',
    avatar_path TEXT NOT NULL DEFAULT '',
    reference_paths TEXT NOT NULL DEFAULT '[]',
    voice_path TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    image_bindings TEXT NOT NULL DEFAULT '[]'
);

CREATE TABLE IF NOT EXISTS project_locations (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    int_ext TEXT NOT NULL DEFAULT '',
    time_hint TEXT NOT NULL DEFAULT '',
    bio TEXT NOT NULL DEFAULT '',
    prompt TEXT NOT NULL DEFAULT '',
    ref_path TEXT NOT NULL DEFAULT '',
    reference_paths TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    image_bindings TEXT NOT NULL DEFAULT '[]'
);

CREATE TABLE IF NOT EXISTS project_props (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    bio TEXT NOT NULL DEFAULT '',
    prompt TEXT NOT NULL DEFAULT '',
    ref_path TEXT NOT NULL DEFAULT '',
    reference_paths TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    image_bindings TEXT NOT NULL DEFAULT '[]'
);

CREATE TABLE IF NOT EXISTS project_scenes (
    id TEXT PRIMARY KEY,
    episode_id TEXT NOT NULL,
    location_id TEXT NOT NULL DEFAULT '',
    heading TEXT NOT NULL DEFAULT '',
    sort_order REAL NOT NULL DEFAULT 0,
    note TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    canvas_x REAL,
    canvas_y REAL,
    FOREIGN KEY (episode_id) REFERENCES project_episodes(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_project_scenes_episode ON project_scenes(episode_id);

CREATE TABLE IF NOT EXISTS project_shots (
    id TEXT PRIMARY KEY,
    scene_id TEXT NOT NULL,
    episode_id TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    dialogue TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'none',
    camera TEXT NOT NULL DEFAULT '',
    duration TEXT NOT NULL DEFAULT '',
    sort_order REAL NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    canvas_x REAL,
    canvas_y REAL,
    FOREIGN KEY (scene_id) REFERENCES project_scenes(id) ON DELETE CASCADE,
    FOREIGN KEY (episode_id) REFERENCES project_episodes(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_project_shots_scene ON project_shots(scene_id);
CREATE INDEX IF NOT EXISTS idx_project_shots_episode ON project_shots(episode_id);

CREATE TABLE IF NOT EXISTS project_assets (
    id TEXT PRIMARY KEY,
    file_path TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL DEFAULT 'file',
    name TEXT NOT NULL DEFAULT '',
    shot_id TEXT NOT NULL DEFAULT '',
    episode_id TEXT NOT NULL DEFAULT '',
    gen_from_asset TEXT NOT NULL DEFAULT '',
    gen_from_prompt TEXT NOT NULL DEFAULT '',
    gen_params TEXT NOT NULL DEFAULT '',
    audio_role TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    canvas_x REAL,
    canvas_y REAL,
    canvas_w REAL
);
CREATE INDEX IF NOT EXISTS idx_project_assets_episode ON project_assets(episode_id);
CREATE INDEX IF NOT EXISTS idx_project_assets_shot ON project_assets(shot_id);

-- 工程画布的手动工作流连线（生成链走 gen_from_asset，不入本表）。
CREATE TABLE IF NOT EXISTS project_asset_links (
    id TEXT PRIMARY KEY,
    from_asset TEXT NOT NULL,
    to_asset TEXT NOT NULL,
    label TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE (from_asset, to_asset),
    FOREIGN KEY (from_asset) REFERENCES project_assets(id) ON DELETE CASCADE,
    FOREIGN KEY (to_asset) REFERENCES project_assets(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_project_asset_links_from ON project_asset_links(from_asset);
CREATE INDEX IF NOT EXISTS idx_project_asset_links_to ON project_asset_links(to_asset);

-- 片段（AI 分段生成的视频分段）：一集拆成多个片段分别生成，按
-- sort_order 拼接成本集成片；产出视频为可空外键（未生成为 NULL）。
CREATE TABLE IF NOT EXISTS project_segments (
    id TEXT PRIMARY KEY,
    episode_id TEXT NOT NULL,
    asset_id TEXT,
    sort_order REAL NOT NULL DEFAULT 0,
    note TEXT NOT NULL DEFAULT '',
    canvas_x REAL,
    canvas_y REAL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    FOREIGN KEY (episode_id) REFERENCES project_episodes(id) ON DELETE CASCADE,
    FOREIGN KEY (asset_id) REFERENCES project_assets(id) ON DELETE SET NULL
);
CREATE INDEX IF NOT EXISTS idx_project_segments_episode ON project_segments(episode_id);

-- 片段输入口的连线（角色/场景/道具/提示词/剧本/其他 → 片段）：来源可
-- 以是库资料、剧本或素材（其他口），片段→片段的续生成线也走本表
-- （from_kind='segment'）；素材间参考线仍走 project_asset_links。
-- to_port 沿用历史：script=剧本口，prompt=提示词口。
-- owner_key 标识连线由哪个节点发出（如 grp:<id>），是资料组的线身份：
-- 同一实体可被多个组认领（跨片段复用），组删线/找组口都按 owner 精确
-- 匹配，不再互相误伤。空串 = 非组来源（默认实体节点/剧本/素材等）。
-- 旧库经 ensure_column 幂等补列，存量行回填空串（渲染按旧规则回退定位）。
CREATE TABLE IF NOT EXISTS project_node_links (
    id TEXT PRIMARY KEY,
    episode_id TEXT NOT NULL,
    from_kind TEXT NOT NULL,
    from_id TEXT NOT NULL,
    to_segment TEXT NOT NULL,
    to_port TEXT NOT NULL,
    created_at TEXT NOT NULL,
    owner_key TEXT NOT NULL DEFAULT '',
    UNIQUE (from_kind, from_id, to_segment, to_port, owner_key),
    FOREIGN KEY (episode_id) REFERENCES project_episodes(id) ON DELETE CASCADE,
    FOREIGN KEY (to_segment) REFERENCES project_segments(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_project_node_links_to ON project_node_links(to_segment);

CREATE TABLE IF NOT EXISTS project_prompts (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    content TEXT NOT NULL DEFAULT '',
    category TEXT NOT NULL DEFAULT '',
    file_path TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS project_episode_characters (
    episode_id TEXT NOT NULL,
    character_id TEXT NOT NULL,
    PRIMARY KEY (episode_id, character_id),
    FOREIGN KEY (episode_id) REFERENCES project_episodes(id) ON DELETE CASCADE,
    FOREIGN KEY (character_id) REFERENCES project_characters(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS project_episode_locations (
    episode_id TEXT NOT NULL,
    location_id TEXT NOT NULL,
    PRIMARY KEY (episode_id, location_id),
    FOREIGN KEY (episode_id) REFERENCES project_episodes(id) ON DELETE CASCADE,
    FOREIGN KEY (location_id) REFERENCES project_locations(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS project_episode_props (
    episode_id TEXT NOT NULL,
    prop_id TEXT NOT NULL,
    PRIMARY KEY (episode_id, prop_id),
    FOREIGN KEY (episode_id) REFERENCES project_episodes(id) ON DELETE CASCADE,
    FOREIGN KEY (prop_id) REFERENCES project_props(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS project_shot_characters (
    shot_id TEXT NOT NULL,
    character_id TEXT NOT NULL,
    PRIMARY KEY (shot_id, character_id),
    FOREIGN KEY (shot_id) REFERENCES project_shots(id) ON DELETE CASCADE,
    FOREIGN KEY (character_id) REFERENCES project_characters(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS project_shot_props (
    shot_id TEXT NOT NULL,
    prop_id TEXT NOT NULL,
    PRIMARY KEY (shot_id, prop_id),
    FOREIGN KEY (shot_id) REFERENCES project_shots(id) ON DELETE CASCADE,
    FOREIGN KEY (prop_id) REFERENCES project_props(id) ON DELETE CASCADE
);
";
