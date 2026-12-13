// 文本纸片正文（读资源文本头部，组件内自持请求）。盒子（.pc-info-script）
// 自身是滚动容器并承担全部盒样式，这里只输出正文段落；文件名由节点头栏
// 展示、不在盒内重复（用户定案：盒语言对齐提示词纸片）。

import { useEffect, useState } from "react";
import { readResourceTextPreview } from "../../../../domain/mediaAssets";

export function TextPaperBody({ path }: { path: string }) {
  const [preview, setPreview] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    readResourceTextPreview(path)
      .then((result) => {
        if (!cancelled) setPreview(result.content);
      })
      .catch(() => {
        if (!cancelled) setPreview("");
      });
    return () => {
      cancelled = true;
    };
  }, [path]);
  if (preview === null) return <p>…</p>;
  return <p>{preview}</p>;
}
