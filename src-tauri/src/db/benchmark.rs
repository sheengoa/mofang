// 规模基准（#[ignore] 手动跑，不进常规测试轮）：1 万条记录量级下核心
// 查询路径的基线数字。此前对账/搜索复杂度只涨不测，用户报「卡」时没有
// 数字可对照；本基准给「满库」表现一个可复现的参照系。
//
// 跑法：pnpm test:rust -- --ignored --nocapture
//   （或 cargo test --lib db::benchmark -- --ignored --nocapture）
// 数字随机器浮动，不做红绿判定；改动对账/搜索/排序相关代码后跑一轮，
// 与上一轮数字对比即可判断是否劣化。
//
// 种子口径：确定性伪随机（固定种子的 xorshift），跨轮跨机器内容分布
// 一致；剪藏 8000 + 资源 2000 共 1 万条，正文 50–2000 字符中英混排，
// 约 8% 命中搜索关键词（真实库里关键词命中的占比远低，此处取偏保守的
// 上界——命中集大时排序与 JSON 组装的开销才显著）。

#[cfg(test)]
mod benchmark {
    use crate::db::{ensure_schema, DbState};
    use base64::engine::general_purpose::STANDARD as BASE64;
    use base64::Engine as _;
    use rusqlite::{params, Connection};
    use std::sync::Mutex;
    use std::time::Instant;
    use tauri::Manager;

    const TOTAL: usize = 10_000;
    const RESOURCE_EVERY: usize = 5; // 每 5 条 1 条资源记录 → 2000 条
    const KEYWORD: &str = "性能基准测试关键词";

    const ZH_SENTENCES: [&str; 8] = [
        "今天把这条分镜的运镜改成了缓慢推进，配合渐强的配乐情绪更饱满。",
        "导出设置选 H.264 高码率，上传后画质明显更稳。",
        "这个账号的选题方向偏干货教程，封面用大字号对比色点击率高。",
        "脚本开头三秒必须抛出钩子，否则完播率掉得很快。",
        "素材库里的参考图按色系分了组，找起来快多了。",
        "提示词里加了体积光和景深，出图的质感立刻不一样。",
        "周三发布的数据最好，晚上八点到十点是粉丝活跃高峰。",
        "把评论区的高赞提问整理成了下一期的选题清单。",
    ];

    const EN_SNIPPETS: [&str; 6] = [
        "Export at H.264 high bitrate for stable quality.",
        "The hook must land within the first three seconds.",
        "Group reference images by color family for faster lookup.",
        "Add volumetric light and depth of field to the prompt.",
        "Prime time for the audience is between 8pm and 10pm.",
        "Turn top-voted comments into the next topic list.",
    ];

    /// 固定种子 xorshift：无需引入 rand 依赖，跨轮分布一致。
    struct Rng(u64);

    impl Rng {
        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next_u64() % n
        }
    }

    fn generate_content(rng: &mut Rng, with_keyword: bool) -> String {
        let mut parts: Vec<&str> = Vec::new();
        let sentence_count = 2 + rng.below(7) as usize; // 2–8 段
        for _ in 0..sentence_count {
            if rng.below(3) == 0 {
                parts.push(EN_SNIPPETS[rng.below(EN_SNIPPETS.len() as u64) as usize]);
            } else {
                parts.push(ZH_SENTENCES[rng.below(ZH_SENTENCES.len() as u64) as usize]);
            }
        }
        let mut content = parts.join("");
        if content.chars().count() < 50 {
            content.push_str("素材散记：随手收集的一段话，凑足最短正文的长度要求。");
        }
        if with_keyword {
            content.push_str("——附注：");
            content.push_str(KEYWORD);
            content.push_str("，命中集样本。");
        }
        content
    }

    fn seed(conn: &Connection) -> (usize, usize) {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let base_ms: f64 = 1_700_000_000_000.0;
        let mut clipboard_count = 0usize;
        let mut resource_count = 0usize;

        let tx = conn.unchecked_transaction().unwrap();
        let mut stmt = tx
            .prepare(
                "INSERT INTO clipboard_records
                 (id, type, content, source_app, created_at, user_api_key, attachments,
                  storage_mode, resource_path, last_used_at, use_count, touched_ms,
                  pinned, sort_order)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, '[]', ?6, ?7, '', ?8, ?9, ?10, ?9)",
            )
            .unwrap();
        for i in 0..TOTAL {
            let is_resource = i % RESOURCE_EVERY == 0;
            let with_keyword = rng.below(100) < 8;
            let content = generate_content(&mut rng, with_keyword);
            let (mode, path) = if is_resource {
                resource_count += 1;
                (
                    "resource",
                    format!("resource-library/seed/asset-{i}.png"),
                )
            } else {
                clipboard_count += 1;
                ("database", String::new())
            };
            // 与真实库同构：created_at 走 RFC3339，排序毫秒拆 sort_order/touched_ms。
            let created_ms = (base_ms - (i as f64) * 60_000.0) as i64;
            let created_at = chrono::DateTime::from_timestamp_millis(created_ms)
                .unwrap()
                .to_rfc3339();
            let use_count = rng.below(500) as i64;
            let pinned = rng.below(100) < 2;
            stmt.execute(params![
                format!("seed-{i}"),
                "text",
                content,
                "benchmark",
                created_at,
                mode,
                path,
                use_count,
                created_ms,
                if pinned { 1 } else { 0 },
            ])
            .unwrap();
        }
        drop(stmt);
        tx.commit().unwrap();
        (clipboard_count, resource_count)
    }

    /// 预热 1 轮 + 计时 5 轮取中位数（毫秒）。
    fn bench<F: FnMut()>(mut f: F) -> f64 {
        f(); // 预热：首次执行含连接态/缓存冷启动，不计入。
        let mut samples: Vec<f64> = Vec::with_capacity(5);
        for _ in 0..5 {
            let start = Instant::now();
            f();
            samples.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
        samples[2]
    }

    fn report(label: &str, median_ms: f64) {
        println!("[benchmark] {label:<38} 中位数 {median_ms:8.2} ms");
    }

    #[test]
    #[ignore = "规模基准：手动跑（--ignored --nocapture），数字作基线参照不做红绿判定"]
    fn benchmark_library_scale_10k() {
        let app = tauri::test::mock_app();
        let conn = Connection::open_in_memory().unwrap();
        ensure_schema(&conn).unwrap();
        let (clipboard_count, resource_count) = seed(&conn);
        app.manage(DbState { conn: Mutex::new(conn) });
        let handle = app.handle().clone();

        println!(
            "[benchmark] 种子规模: 剪藏 {clipboard_count} + 资源 {resource_count} = {TOTAL} 条（in-memory，真实 schema 含 FTS trigram）"
        );

        // 1. 启动首屏：默认排序（pinned → sort_order）取前 200。
        let median = bench(|| {
            crate::db::get_clipboard_records_inner(&handle, None, Some(200), Some(0), None, None, None)
                .unwrap();
        });
        report("列表·默认排序 limit 200（首屏）", median);

        // 2. 最多使用排序（全表聚合 use_count/touched_ms）。
        let median = bench(|| {
            crate::db::get_clipboard_records_inner(
                &handle,
                None,
                Some(200),
                Some(0),
                None,
                None,
                Some("count".to_string()),
            )
            .unwrap();
        });
        report("列表·最多使用排序 limit 200", median);

        // 3. FTS trigram 搜索（≥3 字符走索引子串匹配）。
        let median = bench(|| {
            crate::db::get_clipboard_records_inner(
                &handle,
                Some(KEYWORD.to_string()),
                Some(200),
                Some(0),
                None,
                None,
                None,
            )
            .unwrap();
        });
        report("搜索·FTS trigram（8 字关键词）", median);

        // 4. LIKE 回退（2 字符低于 trigram 下限，全表扫描路径）。
        let median = bench(|| {
            crate::db::get_clipboard_records_inner(
                &handle,
                Some("配乐".to_string()),
                Some(200),
                Some(0),
                None,
                None,
                None,
            )
            .unwrap();
        });
        report("搜索·LIKE 回退（2 字）", median);

        // 5. 资源列表（category=resources，storage_mode 过滤 + 排序）。
        let median = bench(|| {
            crate::db::get_clipboard_records_inner(
                &handle,
                None,
                Some(200),
                Some(0),
                Some("resources".to_string()),
                None,
                None,
            )
            .unwrap();
        });
        report("列表·资源模式 limit 200", median);

        // 6. 深分页（offset 5000，含跳过行成本）。
        let median = bench(|| {
            crate::db::get_clipboard_records_inner(
                &handle,
                None,
                Some(200),
                Some(5000),
                None,
                None,
                None,
            )
            .unwrap();
        });
        report("列表·深分页 offset 5000", median);

        // 7. 单条插入（含 FTS 触发器同步）：100 条取均值。
        let state = handle.state::<DbState>();
        let mut insert_conn = state.conn.lock().unwrap();
        let median = bench(|| {
            for n in 0..100 {
                insert_conn
                    .execute(
                        "INSERT INTO clipboard_records
                         (id, type, content, source_app, created_at, attachments, storage_mode)
                         VALUES (?1, 'text', ?2, 'bench-insert', '2026-01-01T00:00:00Z', '[]', 'database')",
                        params![format!("bench-insert-{}-{n}", crate::infra::clock::now_ms()), ZH_SENTENCES[0]],
                    )
                    .unwrap();
            }
        });
        report("写入·单条插入×100（含 FTS 触发器）", median);
        drop(insert_conn);

        // 8. 使用记录（粘贴成功后记使用时间，粘贴热路径）。
        //    a) 已入库的库内文件 ×5——id 即 resource-file: 形态，主键路径：
        //       不解析路径、不扫表。
        let recorded_ids: Vec<String> = (0..5)
            .map(|n| format!("resource-file:D:/bench-library/组/asset-{n}.png"))
            .collect();
        {
            let state = handle.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            let mut stmt = conn
                .prepare(
                    "INSERT INTO clipboard_records
                     (id, type, content, created_at, storage_mode, resource_path)
                     VALUES (?1, 'file', ?2, '2026-01-01T00:00:00Z', 'resource', ?2)",
                )
                .unwrap();
            for id in &recorded_ids {
                let path = id.trim_start_matches("resource-file:").to_string();
                stmt.execute(params![id, path]).unwrap();
            }
        }
        let median = bench(|| {
            crate::db::touch_clipboard_usage_internal(&handle, &recorded_ids).unwrap();
        });
        report("使用记录·已入库资源 ×5（主键路径）", median);

        //    b) 未入库的自动发现文件 ×5——解析路径 + 按路径匹配 + 补建入库
        //       （兜底路径；每轮换新文件，保证走不到主键）。文件创建在计时外。
        let library =
            std::env::temp_dir().join(format!("mofang-bench-library-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&library).unwrap();
        {
            let state = handle.state::<DbState>();
            let conn = state.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO settings (key, value) VALUES ('resource_library_path', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![library.to_string_lossy().as_ref()],
            )
            .unwrap();
        }
        let mut samples: Vec<f64> = Vec::with_capacity(5);
        for round in 0..6 {
            let ids: Vec<String> = (0..5)
                .map(|n| {
                    let file = library.join(format!("discovered-{round}-{n}.png"));
                    std::fs::write(&file, b"png").unwrap();
                    format!("resource-file:{}", file.to_string_lossy())
                })
                .collect();
            let start = Instant::now();
            crate::db::touch_clipboard_usage_internal(&handle, &ids).unwrap();
            let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
            if round > 0 {
                samples.push(elapsed_ms);
            }
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
        report("使用记录·未入库资源 ×5（解析 + 匹配 + 补建）", samples[2]);

        // 9. 查重聚类：全部已建哈希的资源记录两两比较（O(n²)：2000 张是
        //    200 万对，万级库按 25 倍外推）。哈希用固定种子随机 8 字节。
        {
            let state = handle.state::<DbState>();
            let mut conn = state.conn.lock().unwrap();
            let hashed_ids: Vec<String> = {
                let mut stmt = conn
                    .prepare("SELECT id FROM clipboard_records WHERE storage_mode = 'resource'")
                    .unwrap();
                let ids = stmt
                    .query_map([], |row| row.get::<_, String>(0))
                    .unwrap()
                    .collect::<Result<Vec<_>, _>>()
                    .unwrap();
                ids
            };
            let mut rng = Rng(0x1234_5678_9ABC_DEF0);
            let tx = conn.transaction().unwrap();
            {
                let mut stmt = tx
                    .prepare("UPDATE clipboard_records SET phash_b64 = ?1, phash_state = 1 WHERE id = ?2")
                    .unwrap();
                for id in &hashed_ids {
                    let bytes: Vec<u8> = (0..8).map(|_| rng.next_u64() as u8).collect();
                    stmt.execute(params![BASE64.encode(bytes), id]).unwrap();
                }
            }
            tx.commit().unwrap();
        }
        let median = bench(|| {
            crate::db::phash::find_duplicate_image_groups_blocking(&handle, 5).unwrap();
        });
        report("查重·聚类 2000 张（两两比较）", median);

        // 10. 回收站列表：500 条回收站记录（逐条解析 record_json、与系统
        //     回收站快照对账——测试环境为空快照的 fake 后端）。
        {
            let state = handle.state::<DbState>();
            let mut conn = state.conn.lock().unwrap();
            let tx = conn.transaction().unwrap();
            {
                let mut stmt = tx
                    .prepare(
                        "INSERT INTO trash_items
                         (id, record_id, record_json, file_name, original_path, trash_dir,
                          trashed_at, trashed_ms)
                         VALUES (?1, ?2, ?3, ?4, ?5, '.trash/bench', '2026-01-01T00:00:00Z', 1)",
                    )
                    .unwrap();
                for n in 0..500 {
                    let path = format!("D:/bench-library/组/trashed-{n}.png");
                    let record = serde_json::json!({
                        "id": format!("t-{n}"),
                        "type": "file",
                        "content": path,
                        "storage_mode": "resource",
                        "resource_path": path,
                        "attachments": "[]",
                    });
                    stmt.execute(params![
                        format!("trash-{n}"),
                        format!("t-{n}"),
                        record.to_string(),
                        format!("trashed-{n}.png"),
                        path
                    ])
                    .unwrap();
                }
            }
            tx.commit().unwrap();
        }
        let median = bench(|| {
            crate::db::list_trash_items_internal(&handle).unwrap();
        });
        report("回收站·列表 500 条（对账）", median);
        let _ = std::fs::remove_dir_all(&library);
    }
}
