// 采集域 · 资源化写出：按内容派生安全文件主干、正文占位符渲染为资源
// markdown（截图/视频/附件链接）、事务目录附件落盘、临时名原子提交与
// 自定义命名（覆盖豁免 + 回滚）；测试随代码走。
// 自单文件 clipboard.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与
// 行为不变，共享助手经 use super::* 继承 clipboard::clipboard 模块头。
use super::*;

/// 按内容派生资源管理文件主干：取首个非空行，替换文件系统非法字符，
/// 保留原 60 字符上限，同时受 `max_bytes`（UTF-8 字节数）约束——
/// NAME_MAX 按字节计，中文每字 3 字节，60 个汉字已超 Linux 255 字节上限。
fn sanitize_resource_file_stem(content: &str, max_bytes: usize) -> String {
    let cleaned_content = content
        .replace(crate::clipboard::paste::STASH_IMAGE_PLACEHOLDER, "")
        .replace("[Image #1]", "")
        .replace("[Video #1]", "")
        .replace("[File #1]", "");
    let source = cleaned_content
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("content");
    let mut result = String::new();
    let mut previous_separator = false;
    for character in source.chars() {
        let next = if character.is_whitespace() {
            '-'
        } else if matches!(
            character,
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
        ) {
            '_'
        } else {
            character
        };
        if next == '-' || next == '_' {
            if previous_separator {
                continue;
            }
            previous_separator = true;
        } else {
            previous_separator = false;
        }
        if result.len() + next.len_utf8() > max_bytes {
            break;
        }
        result.push(next);
        if result.chars().count() >= 60 {
            break;
        }
    }
    let result = result.trim_matches(['-', '_']).to_string();
    if result.is_empty() {
        "content".to_string()
    } else {
        result
    }
}

fn render_resource_markdown(
    content: &str,
    relative_image_paths: &[String],
    relative_video_paths: &[String],
    relative_file_paths: &[String],
) -> Result<String, String> {
    let uses_object_placeholders = content.contains(crate::clipboard::paste::STASH_IMAGE_PLACEHOLDER);
    let image_token = |index: usize| -> String {
        if uses_object_placeholders {
            crate::clipboard::paste::STASH_IMAGE_PLACEHOLDER.to_string()
        } else {
            format!("[Image #{}]", index + 1)
        }
    };
    let video_token = |index: usize| -> String { format!("[Video #{}]", index + 1) };
    let file_token = |index: usize| -> String { format!("[File #{}]", index + 1) };

    let mut output = String::new();
    let mut remaining = content;
    let mut image_index = 0usize;
    let mut video_index = 0usize;
    let mut file_index = 0usize;

    // 图片、视频与文件占位符可任意交错：每轮在剩余正文里定位「下一个该
    // 消费的图片 token」「视频 token」「文件 token」，先出现者先替换成
    // 对应链接；与图片序列同语义，缺 token（乱序/缺失）在收尾时报错。
    loop {
        let image_candidate = if image_index < relative_image_paths.len() {
            remaining.find(&image_token(image_index))
        } else {
            None
        };
        let video_candidate = if video_index < relative_video_paths.len() {
            remaining.find(&video_token(video_index))
        } else {
            None
        };
        let file_candidate = if file_index < relative_file_paths.len() {
            remaining.find(&file_token(file_index))
        } else {
            None
        };
        if image_candidate.is_none() && video_candidate.is_none() && file_candidate.is_none() {
            break;
        }
        let take_image = match (image_candidate, video_candidate, file_candidate) {
            // (None, None, None) 已在上方 break，此处仅为穷尽性。
            (Some(image_at), Some(video_at), Some(file_at)) => {
                image_at <= video_at && image_at <= file_at
            }
            (Some(image_at), Some(video_at), None) => image_at <= video_at,
            (Some(image_at), None, Some(file_at)) => image_at <= file_at,
            (Some(_), None, None) => true,
            // 图片耗尽后的视频/文件回合统一交给下方两个分支处理。
            (None, _, _) => false,
        };
        if take_image {
            let position = image_candidate.unwrap_or_default();
            let token = image_token(image_index);
            output.push_str(&remaining[..position]);
            output.push_str(&format!(
                "![截图 {}]({})",
                image_index + 1,
                relative_image_paths[image_index]
            ));
            remaining = &remaining[position + token.len()..];
            image_index += 1;
        } else if video_candidate.is_some()
            && (file_candidate.is_none()
                || video_candidate.unwrap_or_default() <= file_candidate.unwrap_or_default())
        {
            let position = video_candidate.unwrap_or_default();
            let token = video_token(video_index);
            output.push_str(&remaining[..position]);
            output.push_str(&format!(
                "[视频 {}]({})",
                video_index + 1,
                relative_video_paths[video_index]
            ));
            remaining = &remaining[position + token.len()..];
            video_index += 1;
        } else {
            let position = file_candidate.unwrap_or_default();
            let token = file_token(file_index);
            output.push_str(&remaining[..position]);
            output.push_str(&format!(
                "[附件 {}]({})",
                file_index + 1,
                relative_file_paths[file_index]
            ));
            remaining = &remaining[position + token.len()..];
            file_index += 1;
        }
    }
    if image_index < relative_image_paths.len() {
        return Err(format!("缺少图片占位符 {}", image_index + 1));
    }
    if video_index < relative_video_paths.len() {
        return Err(format!("缺少视频占位符 [Video #{}]", video_index + 1));
    }
    if file_index < relative_file_paths.len() {
        return Err(format!("缺少文件占位符 [File #{}]", file_index + 1));
    }
    output.push_str(remaining);
    if !output.ends_with('\n') {
        output.push('\n');
    }
    Ok(output)
}

pub(crate) struct ResourceWriteResult {
    pub(crate) resource_path: String,
    pub(crate) attachment_paths: Vec<String>,
}

pub(crate) fn write_resource_record<R: Runtime>(
    app: &AppHandle<R>,
    record_id: &str,
    content: &str,
    images: &[String],
    videos: &[String],
    files: &[String],
    group_name: &str,
    custom_name: Option<&str>,
    allow_overwrite_path: &str,
) -> Result<ResourceWriteResult, String> {
    let resource_root = crate::db::get_resource_library_dir(app);
    let resource_dir = crate::db::resource_group_path(app, group_name)?;
    if !resource_dir.exists() {
        if group_name.is_empty() {
            std::fs::create_dir_all(&resource_dir)
                .map_err(|e| format!("创建资源库目录失败: {e}"))?;
        } else {
            return Err(user_error(
                codes::RESOURCE_GROUP_MISSING,
                "资源分组不存在",
            ));
        }
    }
    let transaction_id = uuid::Uuid::new_v4().to_string();
    let attachment_dir_name = format!("{record_id}-{transaction_id}");
    let attachment_dir = resource_root
        .join(".copy-creator")
        .join("attachments")
        .join(&attachment_dir_name);
    let mut attachment_paths = Vec::with_capacity(images.len() + videos.len() + files.len());
    // 附件统一存放在资源库根目录的 .copy-creator 下，md 内相对路径
    // 前缀按分组深度补齐（顶层分组一层 ../，嵌套分组逐层递增）。
    let depth = group_name.split('/').filter(|part| !part.is_empty()).count();
    let prefix = "../".repeat(depth);

    let result = (|| -> Result<ResourceWriteResult, String> {
        if !images.is_empty() || !videos.is_empty() || !files.is_empty() {
            std::fs::create_dir_all(&attachment_dir)
                .map_err(|e| format!("创建资源附件目录失败: {e}"))?;
        }

        for (index, image_data) in images.iter().enumerate() {
            let target = attachment_dir.join(format!("image-{}.png", index + 1));
            let target_string = target.to_string_lossy().to_string();
            attachment_paths.push(target_string);
            let bytes = read_image_source(app, image_data)?;
            let image =
                image::load_from_memory(&bytes).map_err(|e| format!("图片格式无效: {e}"))?;
            image
                .save_with_format(&target, image::ImageFormat::Png)
                .map_err(|e| format!("资源图片保存失败: {e}"))?;
        }

        // 视频与文件附件同机制：复制进同一事务目录，保留原文件名（扩展名
        // 决定取回后的可用性）；目录内撞名时在扩展名前插 -n 序号。附件
        // 目录用户不可见且不参与资源发现，短横线序号即足够。
        let copy_attachment_file = |source_text: &str, attachment_dir: &Path| -> Result<(PathBuf, String), String> {
            let source = std::path::PathBuf::from(source_text.trim());
            if !source.is_file() {
                return Err(format!("文件不存在或不是有效文件: {source_text}"));
            }
            let original_name = source
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .ok_or_else(|| format!("文件路径没有文件名: {source_text}"))?;
            let mut target = attachment_dir.join(&original_name);
            let mut serial = 2usize;
            while target.exists() {
                let candidate_name = match original_name.rsplit_once('.') {
                    Some((stem, extension)) if !stem.is_empty() => {
                        format!("{stem}-{serial}.{extension}")
                    }
                    _ => format!("{original_name}-{serial}"),
                };
                target = attachment_dir.join(candidate_name);
                serial += 1;
            }
            std::fs::copy(&source, &target).map_err(|e| format!("资源文件附件复制失败: {e}"))?;
            let stored_name = target
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| original_name.clone());
            Ok((target, stored_name))
        };

        let mut relative_video_paths = Vec::with_capacity(videos.len());
        for video_source in videos {
            let (target, stored_name) = copy_attachment_file(video_source, &attachment_dir)?;
            attachment_paths.push(target.to_string_lossy().to_string());
            relative_video_paths.push(format!(
                "{prefix}.copy-creator/attachments/{attachment_dir_name}/{stored_name}"
            ));
        }

        // 文件附件复制进同一事务目录（复用视频同款复制助手），保留原文件
        // 名；目录内撞名时在扩展名前插 -n 序号。
        let mut relative_file_paths = Vec::with_capacity(files.len());
        for file_source in files {
            let (target, stored_name) = copy_attachment_file(file_source, &attachment_dir)?;
            attachment_paths.push(target.to_string_lossy().to_string());
            relative_file_paths.push(format!(
                "{prefix}.copy-creator/attachments/{attachment_dir_name}/{stored_name}"
            ));
        }

        let extension = if images.is_empty() && videos.is_empty() && files.is_empty() {
            "txt"
        } else {
            "md"
        };
        // 临时名 .{stem}.tmp 比最终名 {stem}.{ext} 更长，按临时名扣减固定开销
        // 得出内容部分字节预算，保证两种文件名都不超过单文件名 255 字节上限。
        let stem_prefix = format!("copy-creator-{record_id}-{transaction_id}-");
        let stem_byte_budget = crate::db::RESOURCE_FILE_NAME_MAX_BYTES
            .saturating_sub(stem_prefix.len() + ".tmp".len() + 1);
        let file_stem = format!(
            "{stem_prefix}{}",
            sanitize_resource_file_stem(content, stem_byte_budget)
        );
        let mut resource_path = resource_dir.join(format!("{file_stem}.{extension}"));
        let file_content = if images.is_empty() && videos.is_empty() && files.is_empty() {
            format!("{content}\n")
        } else {
            let relative_image_paths = (1..=images.len())
                .map(|index| {
                    format!(
                        "{prefix}.copy-creator/attachments/{attachment_dir_name}/image-{index}.png"
                    )
                })
                .collect::<Vec<_>>();
            render_resource_markdown(
                content,
                &relative_image_paths,
                &relative_video_paths,
                &relative_file_paths,
            )?
        };
        let temp_path = resource_dir.join(format!(".{file_stem}.tmp"));
        std::fs::write(&temp_path, file_content).map_err(|e| format!("资源文件写入失败: {e}"))?;
        if let Err(error) = std::fs::rename(&temp_path, &resource_path) {
            let _ = std::fs::remove_file(&temp_path);
            return Err(format!("资源文件提交失败: {error}"));
        }

        // 用户在新建窗口指定了名称：写完管理文件后立即按其命名（复用详情页
        // 重命名的校验链）。编辑保存且目标名与记录旧文件同路径属正常覆盖
        // （旧文件随后由保存流程的旧路径清理移除）；其余重名直接报错。
        // 命名失败必须回滚已写入的管理文件——外层清理只删图片附件，
        // 管理文件残留会被资源发现收录成幽灵条目。
        if let Some(custom_name) = custom_name.map(str::trim).filter(|name| !name.is_empty()) {
            let naming = (|| -> Result<PathBuf, String> {
                let stem = crate::db::validate_resource_rename_stem(custom_name, &resource_path)?;
                let new_file_name = match resource_path.extension().and_then(OsStr::to_str) {
                    Some(extension) => format!("{stem}.{extension}"),
                    None => stem,
                };
                let custom_path = resource_dir.join(&new_file_name);
                if custom_path != resource_path {
                    let overwrites_old = !allow_overwrite_path.is_empty()
                        && resource_paths_equivalent(&custom_path, allow_overwrite_path);
                    if custom_path.exists() && !overwrites_old {
                        return Err(user_error_with(
                            codes::RESOURCE_NAME_EXISTS,
                            &new_file_name,
                            &format!("已存在同名文件：{new_file_name}"),
                        ));
                    }
                    // 覆盖豁免：旧文件先整体挪到隐藏临时名（原子、不销毁）
                    // ——新文件改名失败时原路还原。此前 remove_file + rename
                    // 不是原子对：remove 成功而 rename 失败（杀软/句柄竞争）
                    // 会同时丢掉新旧两份内容。临时名取 .开头 .tmp 结尾的
                    // 资源扫描忽略形态（is_ignored_resource_file），残留也
                    // 不会入 recycle 扫描。
                    let mut retired_path: Option<PathBuf> = None;
                    if custom_path.exists() {
                        let retired = resource_dir.join(format!(
                            ".{}.replacing.tmp",
                            uuid::Uuid::new_v4().simple()
                        ));
                        std::fs::rename(&custom_path, &retired)
                            .map_err(|e| format!("资源文件替换失败: {e}"))?;
                        retired_path = Some(retired);
                    }
                    match std::fs::rename(&resource_path, &custom_path) {
                        Ok(()) => {
                            if let Some(retired) = retired_path {
                                let _ = std::fs::remove_file(&retired);
                            }
                        }
                        Err(error) => {
                            // 还原旧文件（新文件留原位，由外层命名失败清理移除）。
                            if let Some(retired) = retired_path {
                                let _ = std::fs::rename(&retired, &custom_path);
                            }
                            return Err(format!("资源命名失败: {error}"));
                        }
                    }
                    return Ok(custom_path);
                }
                Ok(resource_path.clone())
            })();
            resource_path = match naming {
                Ok(path) => path,
                Err(error) => {
                    let _ = std::fs::remove_file(&resource_path);
                    return Err(error);
                }
            };
        }

        Ok(ResourceWriteResult {
            resource_path: resource_path.to_string_lossy().to_string(),
            attachment_paths: attachment_paths.clone(),
        })
    })();

    if result.is_err() {
        crate::db::remove_resource_record_attachments(app, record_id, &attachment_paths);
    }
    result
}

/// 资源路径等价比较：分隔符归一；Windows 文件系统不区分大小写。
#[cfg(windows)]
fn normalize_resource_path_text(value: &str) -> String {
    value.replace('\\', "/").to_lowercase()
}

#[cfg(not(windows))]
fn normalize_resource_path_text(value: &str) -> String {
    value.replace('\\', "/")
}

pub(crate) fn resource_paths_equivalent(left: &Path, right: &str) -> bool {
    normalize_resource_path_text(&left.to_string_lossy())
        == normalize_resource_path_text(right)
}

#[cfg(test)]
mod tests {
    use super::{render_resource_markdown, sanitize_resource_file_stem};

    #[test]
    fn renders_plain_resource_text_as_a_markdown_image_document() {
        let markdown = render_resource_markdown(
            "截图前\u{FFFC}截图后",
            &[".copy-creator/attachments/item/image-1.png".to_string()],
            &[],
            &[],
        )
        .unwrap();

        assert_eq!(
            markdown,
            "截图前![截图 1](.copy-creator/attachments/item/image-1.png)截图后\n"
        );
    }

    #[test]
    fn renders_interleaved_image_and_file_tokens_in_position_order() {
        let markdown = render_resource_markdown(
            "开头[File #1]中间\u{FFFC}结尾[File #2]",
            &[".copy-creator/attachments/item/image-1.png".to_string()],
            &[],
            &[
                ".copy-creator/attachments/item/报告.pdf".to_string(),
                ".copy-creator/attachments/item/数据.zip".to_string(),
            ],
        )
        .unwrap();

        assert_eq!(
            markdown,
            "开头[附件 1](.copy-creator/attachments/item/报告.pdf)\
             中间![截图 1](.copy-creator/attachments/item/image-1.png)\
             结尾[附件 2](.copy-creator/attachments/item/数据.zip)\n"
        );
    }

    #[test]
    fn renders_video_tokens_in_position_order_among_images_and_files() {
        let markdown = render_resource_markdown(
            "头[Video #1]中\u{FFFC}尾[File #1]",
            &[".copy-creator/attachments/item/image-1.png".to_string()],
            &[".copy-creator/attachments/item/演示.mp4".to_string()],
            &[".copy-creator/attachments/item/材料.zip".to_string()],
        )
        .unwrap();

        assert_eq!(
            markdown,
            "头[视频 1](.copy-creator/attachments/item/演示.mp4)\
             中![截图 1](.copy-creator/attachments/item/image-1.png)\
             尾[附件 1](.copy-creator/attachments/item/材料.zip)\n"
        );
    }

    #[test]
    fn rejects_missing_or_out_of_order_file_tokens_in_markdown() {
        assert!(render_resource_markdown("无占位", &[], &[], &["a.pdf".to_string()]).is_err());
        assert!(render_resource_markdown(
            "[File #2][File #1]",
            &[],
            &[],
            &["a.pdf".to_string(), "b.zip".to_string()],
        )
        .is_err());
        // 视频占位符缺失同样在收尾报错。
        assert!(render_resource_markdown("无视频占位", &[], &["a.mp4".to_string()], &[]).is_err());
    }

    #[test]
    fn generates_a_safe_resource_file_stem_from_visible_content() {
        assert_eq!(
            sanitize_resource_file_stem("  一个/文件:标题\u{FFFC}", 163),
            "一个_文件_标题"
        );
    }

    #[test]
    fn caps_resource_file_stem_by_utf8_bytes_for_multibyte_content() {
        // 回归：60 字符上限按字符计，60 个汉字 180 字节，加上 UUID 前缀后
        // 完整文件名 267 字节超过 NAME_MAX 255 字节，写入报 os error 36。
        let content = "深夜大排档后厨的灶台区，不锈钢灶台与排烟罩。".repeat(10);
        let stem = sanitize_resource_file_stem(&content, 163);
        assert!(stem.len() <= 163);
        // 组装完整临时文件名（copy-creator-{uuid36}-{uuid36}-{stem} 前后缀）不超 255 字节
        let temp_name = format!(
            ".copy-creator-{}-{}-{stem}.tmp",
            "a".repeat(36),
            "b".repeat(36)
        );
        assert!(temp_name.len() <= 255);
        // 截断落在字符边界上：每字 3 字节，163 字节恰好容纳 54 个字（162≤163，55×3=165>163）
        let expected: String = content.chars().take(54).collect();
        assert_eq!(stem, expected);
    }

    #[test]
    fn keeps_char_cap_for_ascii_content_within_byte_budget() {
        // 字节预算不影响纯 ASCII 内容的既有 60 字符上限行为
        assert_eq!(sanitize_resource_file_stem(&"a".repeat(100), 163), "a".repeat(60));
    }
}
