// 粘贴域 · 暂存与资源正文出段：图文暂存的占位符解析（\uFFFC 物件占位与
// [Image/Video/File #N] 字面 token，紧邻视频/文件并入一次文件粘贴）、
// attachments 三段拆分约定、资源 .md 引用格式链接的逆解析。
// 自单文件 paste.rs 按主题拆出（2026-12-14，守卫规则 31）；本文件为纯
// 解析（无共享导入依赖），测试随代码走。
pub(crate) const STASH_IMAGE_PLACEHOLDER: char = '\u{FFFC}';
pub(crate) const STASH_SEGMENT_DELAY_MS: u64 = 180;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StashSegment {
    Text(String),
    Image(String),
    /// 一次文件列表粘贴（CF_HDROP 可一次携带多个）；连续的文件占位符
    /// 合并为同一段，减少注入次数。
    File(Vec<std::path::PathBuf>),
}

/// attachments 拆分约定：图片在前、视频居中、文件在后，分界 = 正文中的
/// 图片占位符数量 + 视频占位符数量（\uFFFC 或按序消费的字面 [Image #N]
/// 计数、按序消费的 [Video #N] 计数——与保存校验同构，正文里用户手打的
/// 更高编号字面量不会误计）。旧记录（图片+文件两类）无视频 token，视频
/// 段恒空，天然兼容。
pub(crate) fn split_stash_attachments(
    content: &str,
    attachments: &[String],
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let image_count = if content.contains(STASH_IMAGE_PLACEHOLDER) {
        content
            .chars()
            .filter(|character| *character == STASH_IMAGE_PLACEHOLDER)
            .count()
    } else {
        let mut remaining = content;
        let mut count = 0usize;
        loop {
            let token = format!("[Image #{}]", count + 1);
            match remaining.find(&token) {
                Some(position) => {
                    remaining = &remaining[position + token.len()..];
                    count += 1;
                }
                None => break,
            }
        }
        count
    };
    let video_count = {
        let mut remaining = content;
        let mut count = 0usize;
        loop {
            let token = format!("[Video #{}]", count + 1);
            match remaining.find(&token) {
                Some(position) => {
                    remaining = &remaining[position + token.len()..];
                    count += 1;
                }
                None => break,
            }
        }
        count
    };
    let image_split = image_count.min(attachments.len());
    let video_split = (image_split + video_count).min(attachments.len());
    (
        attachments[..image_split].to_vec(),
        attachments[image_split..video_split].to_vec(),
        attachments[video_split..].to_vec(),
    )
}

pub(crate) fn parse_stash_segments(
    content: &str,
    images: &[String],
    videos: &[String],
    files: &[String],
) -> Result<Vec<StashSegment>, String> {
    let uses_object_placeholders = content.contains(STASH_IMAGE_PLACEHOLDER);
    if uses_object_placeholders {
        let placeholder_count = content
            .chars()
            .filter(|character| *character == STASH_IMAGE_PLACEHOLDER)
            .count();
        if placeholder_count != images.len() {
            return Err(format!(
                "暂存内容中的图片位置数量为 {placeholder_count}，附件数量为 {}",
                images.len()
            ));
        }
    }
    let image_token = |index: usize| -> String {
        if uses_object_placeholders {
            STASH_IMAGE_PLACEHOLDER.to_string()
        } else {
            format!("[Image #{}]", index + 1)
        }
    };
    let video_token = |index: usize| -> String { format!("[Video #{}]", index + 1) };
    let file_token = |index: usize| -> String { format!("[File #{}]", index + 1) };

    let mut segments = Vec::new();
    let mut remaining = content;
    let mut image_index = 0usize;
    let mut video_index = 0usize;
    let mut file_index = 0usize;

    // 图片、视频与文件占位符可任意交错：每轮消费剩余正文中先出现的那个。
    loop {
        let image_candidate = if image_index < images.len() {
            remaining.find(&image_token(image_index))
        } else {
            None
        };
        let video_candidate = if video_index < videos.len() {
            remaining.find(&video_token(video_index))
        } else {
            None
        };
        let file_candidate = if file_index < files.len() {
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
            // 图片耗尽后的视频/文件回合统一交给下方视频+文件合并分支处理。
            (None, _, _) => false,
        };
        if take_image {
            let position = image_candidate.unwrap_or_default();
            let token = image_token(image_index);
            if !remaining[..position].is_empty() {
                segments.push(StashSegment::Text(remaining[..position].to_string()));
            }
            segments.push(StashSegment::Image(images[image_index].clone()));
            remaining = &remaining[position + token.len()..];
            image_index += 1;
        } else {
            // 视频/文件分支：两者都按「文件列表粘贴」语义出段（CF_HDROP），
            // 视频 token 与文件 token 可任意交错且紧邻时并入同一次粘贴。
            let take_video = video_candidate.is_some()
                && (file_candidate.is_none()
                    || video_candidate.unwrap_or_default() <= file_candidate.unwrap_or_default());
            let (position, token, first_path) = if take_video {
                (
                    video_candidate.unwrap_or_default(),
                    video_token(video_index),
                    videos[video_index].clone(),
                )
            } else {
                (
                    file_candidate.unwrap_or_default(),
                    file_token(file_index),
                    files[file_index].clone(),
                )
            };
            if !remaining[..position].is_empty() {
                segments.push(StashSegment::Text(remaining[..position].to_string()));
            }
            remaining = &remaining[position + token.len()..];
            let mut batch = vec![first_path];
            if take_video {
                video_index += 1;
            } else {
                file_index += 1;
            }
            // 仅紧邻的视频/文件占位（中间无任何文本、无图片占位）并入同一
            // 次文件粘贴；隔着文字的占位各自成段，保持正文阅读顺序。
            loop {
                let next_video_at = if video_index < videos.len() {
                    remaining.find(&video_token(video_index))
                } else {
                    None
                };
                let next_file_at = if file_index < files.len() {
                    remaining.find(&file_token(file_index))
                } else {
                    None
                };
                let next_candidate = match (next_video_at, next_file_at) {
                    (Some(video_at), Some(file_at)) => {
                        Some((video_at.min(file_at), video_at <= file_at))
                    }
                    (Some(video_at), None) => Some((video_at, true)),
                    (None, Some(file_at)) => Some((file_at, false)),
                    (None, None) => None,
                };
                let Some((next_position, next_is_video)) = next_candidate else {
                    break;
                };
                let between = &remaining[..next_position];
                let next_image_at = if image_index < images.len() {
                    remaining.find(&image_token(image_index))
                } else {
                    None
                };
                if !between.is_empty() || next_image_at.is_some_and(|at| at < next_position) {
                    break;
                }
                let next_token = if next_is_video {
                    let token = video_token(video_index);
                    video_index += 1;
                    token
                } else {
                    let token = file_token(file_index);
                    file_index += 1;
                    token
                };
                remaining = &remaining[next_position + next_token.len()..];
                batch.push(if next_is_video {
                    videos[video_index - 1].clone()
                } else {
                    files[file_index - 1].clone()
                });
            }
            segments.push(StashSegment::File(
                batch.iter().map(std::path::PathBuf::from).collect(),
            ));
        }
    }
    if image_index < images.len() {
        return Err(format!("暂存内容缺少图片占位符 {}", image_token(image_index)));
    }
    if video_index < videos.len() {
        return Err(format!(
            "暂存内容缺少视频占位符 {}",
            video_token(video_index)
        ));
    }
    if file_index < files.len() {
        return Err(format!("暂存内容缺少文件占位符 {}", file_token(file_index)));
    }
    if !remaining.is_empty() {
        segments.push(StashSegment::Text(remaining.to_string()));
    }
    Ok(segments)
}

/// 资源 .md 引用格式链接前缀（render_resource_markdown 的写出形态）：
/// 图片 `![截图 N](相对路径)`、视频 `[视频 N](相对路径)`、附件
/// `[附件 N](相对路径)`。视频与附件在粘贴语义里同为文件列表段。
const RESOURCE_MD_IMAGE_LINK_PREFIX: &str = "![截图 ";
const RESOURCE_MD_VIDEO_LINK_PREFIX: &str = "[视频 ";
const RESOURCE_MD_FILE_LINK_PREFIX: &str = "[附件 ";

/// 从 markdown 链接语法 `](相对路径)` 中取到 `)` 前的目标原文。
/// 找不到闭合 `)` 视为普通文本返回 None；归一在 join 基准目录时进行
/// （`..` 必须相对基准目录上跳——对相对路径单独归一会在空 PathBuf 上
/// pop 成空操作，`..` 语义被吞掉，实测踩坑）。
fn take_resource_md_link_target(text: &str) -> Option<(std::path::PathBuf, usize)> {
    let open = text.find("](")?;
    let close = text[open + 2..].find(')')?;
    let raw = &text[open + 2..open + 2 + close];
    if raw.is_empty() {
        return None;
    }
    Some((std::path::PathBuf::from(raw), open + 2 + close + 1))
}

/// 链接目标落位：基准目录（.md 所在目录）出发逐组件消化相对路径
/// （`.` 消去、`..` 上跳——`../{prefix}.copy-creator/…` 落到库内附件目录）。
fn resolve_resource_md_target(base_dir: &std::path::Path, target: &std::path::Path) -> std::path::PathBuf {
    let mut normalized = base_dir.to_path_buf();
    for component in target.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

/// 文件承载文本资源的正文出段：详情编辑/启动归一后 DB content 已是文件
/// 路径，token 解析不适用——文件是唯一事实来源，直接读正文按引用格式
/// 出段（与 render_resource_markdown 的写出形态互为逆操作）。视频与附件
/// 紧邻时并入同一次文件列表粘贴（与 parse_stash_segments 的合并语义
/// 一致）；胶囊在编辑中删除后其链接不复存在，对应附件自然不再粘贴。
/// 未识别的链接语法（用户手打的相似文本）按普通文本保留。
pub(crate) fn parse_resource_markdown_segments(
    markdown: &str,
    base_dir: &std::path::Path,
) -> Vec<StashSegment> {
    let mut segments = Vec::new();
    let mut cursor = markdown;
    // 紧邻视频/附件合并批次：Some 时下一链接若同为视频/附件且与上一链接
    // 之间无任何文本，则并入批次；否则先落地批次再开新段。
    let mut batch: Option<Vec<std::path::PathBuf>> = None;
    let flush_batch = |segments: &mut Vec<StashSegment>, batch: &mut Option<Vec<std::path::PathBuf>>| {
        if let Some(paths) = batch.take() {
            segments.push(StashSegment::File(paths));
        }
    };

    loop {
        let image_at = cursor.find(RESOURCE_MD_IMAGE_LINK_PREFIX);
        let video_at = cursor.find(RESOURCE_MD_VIDEO_LINK_PREFIX);
        let file_at = cursor.find(RESOURCE_MD_FILE_LINK_PREFIX);
        let Some(next_at) = [image_at, video_at, file_at]
            .into_iter()
            .flatten()
            .min()
        else {
            break;
        };
        let (is_image, is_video) = if Some(next_at) == image_at {
            (true, false)
        } else {
            (false, Some(next_at) == video_at)
        };
        let prefix_len = if is_image {
            RESOURCE_MD_IMAGE_LINK_PREFIX.len()
        } else if is_video {
            RESOURCE_MD_VIDEO_LINK_PREFIX.len()
        } else {
            RESOURCE_MD_FILE_LINK_PREFIX.len()
        };
        let after_prefix = &cursor[next_at + prefix_len..];
        // 前缀后必须紧跟数字序号与 `](目标)`（如 `1](../…)`）；用户手打的
        // 相似文本（无序号/无闭合括号）不构成链接——保守终止扫描，剩余
        // 正文按文本出段（render 只写合法链接，此分支理论不可达）。
        let Some(digit_at) = after_prefix.find(|character: char| character.is_ascii_digit()) else {
            break;
        };
        if after_prefix[..digit_at].chars().any(|character| !character.is_ascii_whitespace()) {
            break;
        }
        let Some((target, consumed)) = take_resource_md_link_target(&after_prefix[digit_at..]) else {
            break;
        };
        let between = &cursor[..next_at];
        let link_total_len = next_at + prefix_len + digit_at + consumed;
        if is_image {
            flush_batch(&mut segments, &mut batch);
            if !between.is_empty() {
                segments.push(StashSegment::Text(between.to_string()));
            }
            segments.push(StashSegment::Image(
                resolve_resource_md_target(base_dir, &target).to_string_lossy().to_string(),
            ));
        } else {
            let adjacent = between.is_empty() && batch.is_some();
            if !adjacent {
                flush_batch(&mut segments, &mut batch);
                if !between.is_empty() {
                    segments.push(StashSegment::Text(between.to_string()));
                }
                batch = Some(Vec::new());
            }
            if let Some(paths) = batch.as_mut() {
                paths.push(resolve_resource_md_target(base_dir, &target));
            }
        }
        cursor = &cursor[link_total_len..];
    }
    flush_batch(&mut segments, &mut batch);
    let tail = cursor;
    if !tail.is_empty() {
        segments.push(StashSegment::Text(tail.to_string()));
    }
    segments
}

#[cfg(test)]
mod tests {
    use super::{
        parse_resource_markdown_segments, parse_stash_segments,
        StashSegment, STASH_IMAGE_PLACEHOLDER,
    };

    /// 引用格式解析的基准目录（.md 所在目录）：链接写 `../…` 落到附件目录。
    fn md_dir() -> std::path::PathBuf {
        std::path::PathBuf::from("C:/lib/镜头产出/1128")
    }

    fn md_path(relative: &str) -> std::path::PathBuf {
        // 与解析器同词法归一：从基准目录出发逐组件消化（.. 上跳、. 消去），
        // 期待值与实际输出同构（Windows 下分隔符同为 PathBuf join 产物）。
        let mut normalized = md_dir();
        for component in std::path::Path::new(relative).components() {
            match component {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    normalized.pop();
                }
                other => normalized.push(other.as_os_str()),
            }
        }
        normalized
    }

    #[test]
    fn parses_resource_markdown_links_in_document_order() {
        let markdown = "开头文字\n![截图 1](../.copy-creator/attachments/x/image-1.png)\n中间说明[附件 1](../.copy-creator/attachments/x/doc.pdf)结尾";
        let segments = parse_resource_markdown_segments(markdown, &md_dir());
        assert_eq!(
            segments,
            vec![
                StashSegment::Text("开头文字\n".to_string()),
                StashSegment::Image(md_path("../.copy-creator/attachments/x/image-1.png").to_string_lossy().to_string()),
                StashSegment::Text("\n中间说明".to_string()),
                StashSegment::File(vec![md_path("../.copy-creator/attachments/x/doc.pdf")]),
                StashSegment::Text("结尾".to_string()),
            ]
        );
    }

    #[test]
    fn parses_resource_markdown_parent_dir_resolution() {
        // `..` 词法归一：../ 从 .md 目录上跳一层，不残留 ParentDir 组件。
        // 期望值独立构造（join 出本机分隔符），不借解析器同款归一逻辑。
        let markdown = "![截图 1](../.copy-creator/attachments/x/image-1.png)";
        let segments = parse_resource_markdown_segments(markdown, &md_dir());
        let expected = std::path::PathBuf::from("C:/lib/镜头产出")
            .join(".copy-creator")
            .join("attachments")
            .join("x")
            .join("image-1.png");
        assert_eq!(
            segments,
            vec![StashSegment::Image(expected.to_string_lossy().to_string())]
        );
    }

    #[test]
    fn merges_adjacent_video_and_file_links_into_one_file_batch() {
        // 紧邻的视频/附件并入同一次文件列表粘贴；隔着文字的各自成段。
        let markdown = "前文\n[视频 1](../a/clip.mp4)[附件 1](../a/doc.pdf)\n分隔文字\n[附件 2](../a/另一份.pdf)";
        let segments = parse_resource_markdown_segments(markdown, &md_dir());
        assert_eq!(
            segments,
            vec![
                StashSegment::Text("前文\n".to_string()),
                StashSegment::File(vec![
                    md_path("../a/clip.mp4"),
                    md_path("../a/doc.pdf"),
                ]),
                StashSegment::Text("\n分隔文字\n".to_string()),
                StashSegment::File(vec![md_path("../a/另一份.pdf")]),
            ]
        );
    }

    #[test]
    fn image_link_between_file_links_splits_batches() {
        let markdown = "[附件 1](../a/a.pdf)![截图 1](../a/pic.png)[附件 2](../a/b.pdf)";
        let segments = parse_resource_markdown_segments(markdown, &md_dir());
        assert_eq!(
            segments,
            vec![
                StashSegment::File(vec![md_path("../a/a.pdf")]),
                StashSegment::Image(md_path("../a/pic.png").to_string_lossy().to_string()),
                StashSegment::File(vec![md_path("../a/b.pdf")]),
            ]
        );
    }

    #[test]
    fn hand_typed_similar_text_stays_plain() {
        // 无序号/无闭合括号的相似文本不是链接：整体按文本出段。
        let markdown = "看看这个![截图 没有序号] 和 [附件 没有括号 的正文";
        let segments = parse_resource_markdown_segments(markdown, &md_dir());
        assert_eq!(
            segments,
            vec![StashSegment::Text(markdown.to_string())]
        );
    }

    #[test]
    fn plain_markdown_without_links_is_single_text_segment() {
        let segments = parse_resource_markdown_segments("纯文本正文\n", &md_dir());
        assert_eq!(segments, vec![StashSegment::Text("纯文本正文\n".to_string())]);
    }

    #[test]
    fn parses_text_and_images_in_document_order() {
        let segments = parse_stash_segments(
            "开始\n[Image #1]\n中间[Image #2]结束",
            &["first.png".to_string(), "second.png".to_string()],
            &[],
            &[],
        )
        .unwrap();

        assert_eq!(
            segments,
            vec![
                StashSegment::Text("开始\n".to_string()),
                StashSegment::Image("first.png".to_string()),
                StashSegment::Text("\n中间".to_string()),
                StashSegment::Image("second.png".to_string()),
                StashSegment::Text("结束".to_string()),
            ]
        );
    }

    #[test]
    fn rejects_missing_image_placeholder() {
        let error =
            parse_stash_segments("只有文字", &["first.png".to_string()], &[], &[]).unwrap_err();

        assert!(error.contains("[Image #1]"));
    }

    #[test]
    fn parses_object_placeholders_without_consuming_visible_text() {
        let content = format!("字面 [Image #1]{STASH_IMAGE_PLACEHOLDER}结束");
        let segments =
            parse_stash_segments(&content, &["first.png".to_string()], &[], &[]).unwrap();

        assert_eq!(
            segments,
            vec![
                StashSegment::Text("字面 [Image #1]".to_string()),
                StashSegment::Image("first.png".to_string()),
                StashSegment::Text("结束".to_string()),
            ]
        );
    }

    #[test]
    fn rejects_mismatched_object_placeholder_count() {
        let error = parse_stash_segments(
            "\u{FFFC}",
            &["first.png".to_string(), "second.png".to_string()],
            &[],
            &[],
        )
        .unwrap_err();

        assert!(error.contains("附件数量"));
    }

    #[test]
    fn merges_consecutive_file_placeholders_into_one_file_segment() {
        let segments = parse_stash_segments(
            "附件：[File #1][File #2]与[File #3]正文",
            &[],
            &[],
            &["a.pdf".to_string(), "b.zip".to_string(), "c.txt".to_string()],
        )
        .unwrap();

        assert_eq!(
            segments,
            vec![
                StashSegment::Text("附件：".to_string()),
                StashSegment::File(vec![
                    std::path::PathBuf::from("a.pdf"),
                    std::path::PathBuf::from("b.zip"),
                ]),
                StashSegment::Text("与".to_string()),
                StashSegment::File(vec![std::path::PathBuf::from("c.txt")]),
                StashSegment::Text("正文".to_string()),
            ]
        );
    }

    #[test]
    fn parses_mixed_image_and_file_segments_in_position_order() {
        let content = "前[File #1]中\u{FFFC}又[File #2]后[Image #1]尾";
        let segments = parse_stash_segments(
            content,
            &["first.png".to_string()],
            &[],
            &["a.pdf".to_string(), "b.zip".to_string()],
        )
        .unwrap();

        // object 模式优先：字面 [Image #1] 是可见文本，随尾段原样保留。
        assert_eq!(
            segments,
            vec![
                StashSegment::Text("前".to_string()),
                StashSegment::File(vec![std::path::PathBuf::from("a.pdf")]),
                StashSegment::Text("中".to_string()),
                StashSegment::Image("first.png".to_string()),
                StashSegment::Text("又".to_string()),
                StashSegment::File(vec![std::path::PathBuf::from("b.zip")]),
                StashSegment::Text("后[Image #1]尾".to_string()),
            ]
        );
    }

    #[test]
    fn rejects_missing_file_placeholder() {
        let error =
            parse_stash_segments("只有文字", &[], &[], &["a.pdf".to_string()]).unwrap_err();

        assert!(error.contains("[File #1]"));
    }

    #[test]
    fn splits_attachments_images_before_files_by_placeholder_count() {
        // 字面计数按序消费：正文里手打的更高编号字面量不计入分界——
        // [Image #2] 缺席使有序扫描停在 1，多余附件归文件侧。
        let content = "正文[Image #1]提到[Image #5]字样";
        let (images, videos, files) = super::split_stash_attachments(
            content,
            &["a.png".to_string(), "b.png".to_string(), "c.pdf".to_string()],
        );
        assert_eq!(images, vec!["a.png".to_string()]);
        assert_eq!(videos, Vec::<String>::new());
        assert_eq!(files, vec!["b.png".to_string(), "c.pdf".to_string()]);

        let (images, videos, files) = super::split_stash_attachments(
            &format!("图{STASH_IMAGE_PLACEHOLDER}附件[File #1]"),
            &["a.png".to_string(), "c.pdf".to_string()],
        );
        assert_eq!(images, vec!["a.png".to_string()]);
        assert_eq!(videos, Vec::<String>::new());
        assert_eq!(files, vec!["c.pdf".to_string()]);
    }

    #[test]
    fn splits_attachments_images_videos_then_files_by_token_counts() {
        // 三段约定：图片 → 视频 → 文件，视频边界 = 图片占位数 + [Video #N]
        // 按序计数；旧两类记录无视频 token，视频段恒空。
        let content = "文[Image #1]案[Video #1]尾[File #1]";
        let (images, videos, files) = super::split_stash_attachments(
            content,
            &[
                "a.png".to_string(),
                "clip.mp4".to_string(),
                "材料.zip".to_string(),
            ],
        );
        assert_eq!(images, vec!["a.png".to_string()]);
        assert_eq!(videos, vec!["clip.mp4".to_string()]);
        assert_eq!(files, vec!["材料.zip".to_string()]);

        // 无视频 token 的旧记录：视频段空、文件段照旧。
        let (images, videos, files) = super::split_stash_attachments(
            "旧记录[Image #1][File #1]",
            &["a.png".to_string(), "材料.zip".to_string()],
        );
        assert_eq!(images, vec!["a.png".to_string()]);
        assert_eq!(videos, Vec::<String>::new());
        assert_eq!(files, vec!["材料.zip".to_string()]);
    }

    #[test]
    fn parses_video_tokens_as_file_segments_in_position_order() {
        // 视频 token 与文件 token 同走「文件列表粘贴」语义（CF_HDROP）：
        // 位置序消费，紧邻的视频+文件占位并入同一次粘贴。
        let segments = parse_stash_segments(
            "头[Video #1]中[Video #2][File #1]尾[Image #1]末[File #2]",
            &["first.png".to_string()],
            &["clip-a.mp4".to_string(), "clip-b.mp4".to_string()],
            &["a.pdf".to_string(), "b.zip".to_string()],
        )
        .unwrap();

        assert_eq!(
            segments,
            vec![
                StashSegment::Text("头".to_string()),
                StashSegment::File(vec![std::path::PathBuf::from("clip-a.mp4")]),
                StashSegment::Text("中".to_string()),
                StashSegment::File(vec![
                    std::path::PathBuf::from("clip-b.mp4"),
                    std::path::PathBuf::from("a.pdf"),
                ]),
                StashSegment::Text("尾".to_string()),
                StashSegment::Image("first.png".to_string()),
                StashSegment::Text("末".to_string()),
                StashSegment::File(vec![std::path::PathBuf::from("b.zip")]),
            ]
        );
    }

    #[test]
    fn rejects_missing_video_placeholder() {
        let error =
            parse_stash_segments("只有文字", &[], &["clip.mp4".to_string()], &[]).unwrap_err();

        assert!(error.contains("[Video #1]"));
    }
}
